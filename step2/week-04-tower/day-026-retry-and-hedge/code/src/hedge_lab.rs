use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::runtime::Builder;
use tokio::time::{Instant, sleep};
use tower::hedge::{Hedge, Policy as HedgePolicy};
use tower::{BoxError, Service, ServiceExt};

#[derive(Clone)]
struct HedgeReq {
    idempotent: bool,
    clones: Arc<AtomicUsize>,
}

impl HedgeReq {
    fn new(idempotent: bool, clones: Arc<AtomicUsize>) -> Self {
        Self { idempotent, clones }
    }
}

/// 第 1 次尝试慢（200ms），第 2 次对冲尝试快（5ms），直观展示 Hedge 削尾延迟与额外成本。
#[derive(Clone)]
struct TailLatencyBackend {
    calls: Arc<AtomicUsize>,
}

impl Service<HedgeReq> for TailLatencyBackend {
    type Response = &'static str;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, _req: HedgeReq) -> Self::Future {
        let attempt = self.calls.fetch_add(1, Ordering::AcqRel) + 1;
        let delay = if attempt == 1 {
            Duration::from_millis(200)
        } else {
            Duration::from_millis(5)
        };
        Box::pin(async move {
            sleep(delay).await;
            Ok(if attempt == 1 { "primary" } else { "hedged" })
        })
    }
}

#[derive(Clone)]
struct IdempotentHedgePolicy;

impl HedgePolicy<HedgeReq> for IdempotentHedgePolicy {
    fn clone_request(&self, req: &HedgeReq) -> Option<HedgeReq> {
        if req.idempotent {
            req.clones.fetch_add(1, Ordering::Relaxed);
            Some(req.clone())
        } else {
            None
        }
    }

    fn can_retry(&self, req: &HedgeReq) -> bool {
        req.idempotent
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HedgeOutcome {
    pub winner: &'static str,
    pub latency_ms: u64,
    pub backend_calls: usize,
    pub clone_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HedgeReport {
    pub idempotent: HedgeOutcome,
    pub non_idempotent: HedgeOutcome,
}

pub fn run_hedge_experiment() -> HedgeReport {
    let run_one = |idempotent: bool| {
        let rt = Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("paused runtime");

        rt.block_on(async move {
            let calls = Arc::new(AtomicUsize::new(0));
            let clones = Arc::new(AtomicUsize::new(0));
            let inner = TailLatencyBackend {
                calls: Arc::clone(&calls),
            };
            // 预置 10ms 延迟直方图，确保 p90 触发点固定在 ~10ms。
            let mut hedged = Hedge::new_with_mock_latencies(
                inner,
                IdempotentHedgePolicy,
                1,
                0.9,
                Duration::from_secs(10),
                &[10, 10, 10, 10, 10],
            );

            let start = Instant::now();
            let req = HedgeReq::new(idempotent, Arc::clone(&clones));
            let winner = hedged.ready().await.unwrap().call(req).await.unwrap();
            let latency_ms = start.elapsed().as_millis() as u64;

            HedgeOutcome {
                winner,
                latency_ms,
                backend_calls: calls.load(Ordering::Acquire),
                clone_count: clones.load(Ordering::Acquire),
            }
        })
    };

    HedgeReport {
        idempotent: run_one(true),
        non_idempotent: run_one(false),
    }
}
