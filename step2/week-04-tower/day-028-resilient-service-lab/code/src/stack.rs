use crate::metrics::MetricsHandle;
use futures_core::Stream;
use std::collections::HashMap;
use std::convert::Infallible;
use std::future::{self, Future};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::sleep;
use tower::balance::p2c::Balance;
use tower::buffer::Buffer;
use tower::discover::Change;
use tower::load::{CompleteOnResponse, PeakEwmaDiscover};
use tower::retry::Policy;
use tower::retry::budget::{Budget, TpsBudget};
use tower::{BoxError, Service, ServiceBuilder};

#[derive(Clone)]
pub struct StackRequest {
    pub id: u32,
    pub idempotent: bool,
}

pub struct ChannelDiscover<K, S> {
    rx: mpsc::UnboundedReceiver<Change<K, S>>,
}

#[derive(Clone)]
pub struct DiscoverTx<K, S> {
    tx: mpsc::UnboundedSender<Change<K, S>>,
}

impl<K, S> DiscoverTx<K, S> {
    pub fn insert(&self, key: K, svc: S) {
        let _ = self.tx.send(Change::Insert(key, svc));
    }

    pub fn remove(&self, key: K) {
        let _ = self.tx.send(Change::Remove(key));
    }
}

pub fn channel_discover<K, S>() -> (DiscoverTx<K, S>, ChannelDiscover<K, S>) {
    let (tx, rx) = mpsc::unbounded_channel();
    (DiscoverTx { tx }, ChannelDiscover { rx })
}

impl<K, S> Stream for ChannelDiscover<K, S> {
    type Item = Result<Change<K, S>, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx).map(|opt| opt.map(Ok))
    }
}

/// 可注入延迟、瞬态失败次数的后端端点。
#[derive(Clone)]
pub struct BackendEndpoint {
    pub name: &'static str,
    delay_ms: Arc<AtomicU64>,
    fail_first_n: usize,
    always_fail: Arc<AtomicBool>,
    attempts: Arc<Mutex<HashMap<u32, usize>>>,
    metrics: MetricsHandle,
}

impl BackendEndpoint {
    pub fn new(
        name: &'static str,
        delay_ms: u64,
        fail_first_n: usize,
        metrics: MetricsHandle,
    ) -> Self {
        Self {
            name,
            delay_ms: Arc::new(AtomicU64::new(delay_ms)),
            fail_first_n,
            always_fail: Arc::new(AtomicBool::new(false)),
            attempts: Arc::new(Mutex::new(HashMap::new())),
            metrics,
        }
    }

    pub fn set_delay_ms(&self, ms: u64) {
        self.delay_ms.store(ms, Ordering::Release);
    }

    pub fn set_always_fail(&self, fail: bool) {
        self.always_fail.store(fail, Ordering::Release);
    }
}

impl Service<StackRequest> for BackendEndpoint {
    type Response = &'static str;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: StackRequest) -> Self::Future {
        let name = self.name;
        let delay = Duration::from_millis(self.delay_ms.load(Ordering::Acquire));
        let always_fail = self.always_fail.load(Ordering::Acquire);
        self.metrics.record_hit(name);
        let attempt = {
            let mut map = self.attempts.lock().unwrap();
            let c = map.entry(req.id).or_insert(0);
            *c += 1;
            *c
        };
        let fail_first_n = self.fail_first_n;

        Box::pin(async move {
            if !delay.is_zero() {
                sleep(delay).await;
            }
            if always_fail || attempt <= fail_first_n {
                Err(format!("endpoint {name} transient error (attempt {attempt})").into())
            } else {
                Ok(name)
            }
        })
    }
}

/// 组合重试预算与可观测指标的 `Policy`。
#[derive(Clone)]
pub struct StackRetryPolicy {
    max_retries: usize,
    remaining: usize,
    budget: Arc<TpsBudget>,
    metrics: MetricsHandle,
}

impl StackRetryPolicy {
    pub fn new(max_retries: usize, budget: Arc<TpsBudget>, metrics: MetricsHandle) -> Self {
        Self {
            max_retries,
            remaining: max_retries,
            budget,
            metrics,
        }
    }
}

impl Policy<StackRequest, &'static str, BoxError> for StackRetryPolicy {
    type Future = future::Ready<()>;

    fn retry(
        &mut self,
        req: &mut StackRequest,
        result: &mut Result<&'static str, BoxError>,
    ) -> Option<Self::Future> {
        match result {
            Ok(_) => {
                self.budget.deposit();
                self.remaining = self.max_retries;
                None
            }
            Err(_) => {
                if !req.idempotent || self.remaining == 0 {
                    return None;
                }
                if !self.budget.withdraw() {
                    self.metrics.inc(|m| m.budget_exhausted += 1);
                    return None;
                }
                self.remaining -= 1;
                self.metrics.inc(|m| m.retried += 1);
                Some(future::ready(()))
            }
        }
    }

    fn clone_request(&mut self, req: &StackRequest) -> Option<StackRequest> {
        req.idempotent.then(|| req.clone())
    }
}

pub type BufferedBackend = Buffer<StackRequest, <Balance<PeakEwmaDiscover<ChannelDiscover<&'static str, BackendEndpoint>>, StackRequest> as Service<StackRequest>>::Future>;

/// 构造共享的 `Buffer + P2C Balance + PeakEWMA` 后端，必须在 Tokio runtime 内调用。
pub fn build_buffered_p2c(
    discover: ChannelDiscover<&'static str, BackendEndpoint>,
    buffer_bound: usize,
) -> BufferedBackend {
    let load_discover = PeakEwmaDiscover::new(
        discover,
        Duration::from_millis(10),
        Duration::from_secs(1),
        CompleteOnResponse::default(),
    );
    let lb = Balance::new(load_discover);
    Buffer::new(lb, buffer_bound)
}

/// 在 `BufferedBackend` 之上叠加 `Retry(TpsBudget) + Timeout(60ms) + ConcurrencyLimit(4)`。
pub fn build_resilient_client(
    backend: BufferedBackend,
    budget: Arc<TpsBudget>,
    metrics: MetricsHandle,
    timeout: Duration,
    concurrency: usize,
) -> impl Service<StackRequest, Response = &'static str, Error = BoxError, Future = impl Future<Output = Result<&'static str, BoxError>> + Send> + Clone
{
    ServiceBuilder::new()
        .retry(StackRetryPolicy::new(2, budget, metrics))
        .timeout(timeout)
        .concurrency_limit(concurrency)
        .service(backend)
}

/// 过载快速拒绝栈：`LoadShed + ConcurrencyLimit(2)`。
pub fn build_shed_client(
    backend: BufferedBackend,
    concurrency: usize,
) -> impl Service<StackRequest, Response = &'static str, Error = BoxError, Future = impl Future<Output = Result<&'static str, BoxError>> + Send> + Clone
{
    ServiceBuilder::new()
        .load_shed()
        .concurrency_limit(concurrency)
        .service(backend)
}
