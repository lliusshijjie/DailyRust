use std::collections::HashMap;
use std::future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::runtime::Builder;
use tower::retry::Policy;
use tower::retry::budget::{Budget, TpsBudget};
use tower::{BoxError, Service, ServiceBuilder, ServiceExt};

/// 带克隆计数的请求，用来量化 `Retry` 每次重试对请求克隆的开销。
pub struct TrackedRequest {
    pub id: u32,
    pub idempotent: bool,
    pub clone_count: Arc<AtomicUsize>,
}

impl Clone for TrackedRequest {
    fn clone(&self) -> Self {
        self.clone_count.fetch_add(1, Ordering::Relaxed);
        Self {
            id: self.id,
            idempotent: self.idempotent,
            clone_count: Arc::clone(&self.clone_count),
        }
    }
}

/// 瞬态故障后端：每个 `req.id` 前 `fail_per_req` 次返回错误，之后返回成功。
#[derive(Clone)]
pub struct FlakyBackend {
    fail_per_req: usize,
    attempts: Arc<Mutex<HashMap<u32, usize>>>,
    total_calls: Arc<AtomicUsize>,
}

impl FlakyBackend {
    pub fn new(fail_per_req: usize, total_calls: Arc<AtomicUsize>) -> Self {
        Self {
            fail_per_req,
            attempts: Arc::new(Mutex::new(HashMap::new())),
            total_calls,
        }
    }
}

impl Service<TrackedRequest> for FlakyBackend {
    type Response = String;
    type Error = BoxError;
    type Future = future::Ready<Result<Self::Response, Self::Error>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: TrackedRequest) -> Self::Future {
        self.total_calls.fetch_add(1, Ordering::Relaxed);
        let mut map = self.attempts.lock().unwrap();
        let entry = map.entry(req.id).or_insert(0);
        *entry += 1;
        if *entry <= self.fail_per_req {
            future::ready(Err(format!("transient failure #{} for {}", *entry, req.id).into()))
        } else {
            future::ready(Ok(format!("ok:{}", req.id)))
        }
    }
}

/// 带最大重试次数与可选 `TpsBudget` 的重试策略。
#[derive(Clone)]
pub struct BudgetRetryPolicy {
    max_retries: usize,
    remaining: usize,
    budget: Option<Arc<TpsBudget>>,
    budget_exhausted: Arc<AtomicUsize>,
}

impl BudgetRetryPolicy {
    pub fn new(
        max_retries: usize,
        budget: Option<Arc<TpsBudget>>,
        budget_exhausted: Arc<AtomicUsize>,
    ) -> Self {
        Self {
            max_retries,
            remaining: max_retries,
            budget,
            budget_exhausted,
        }
    }
}

impl Policy<TrackedRequest, String, BoxError> for BudgetRetryPolicy {
    type Future = future::Ready<()>;

    fn retry(
        &mut self,
        req: &mut TrackedRequest,
        result: &mut Result<String, BoxError>,
    ) -> Option<Self::Future> {
        match result {
            Ok(_) => {
                if let Some(b) = &self.budget {
                    b.deposit();
                }
                self.remaining = self.max_retries;
                None
            }
            Err(_) => {
                if !req.idempotent || self.remaining == 0 {
                    return None;
                }
                if let Some(b) = &self.budget
                    && !b.withdraw()
                {
                    self.budget_exhausted.fetch_add(1, Ordering::Relaxed);
                    return None;
                }
                self.remaining -= 1;
                Some(future::ready(()))
            }
        }
    }

    fn clone_request(&mut self, req: &TrackedRequest) -> Option<TrackedRequest> {
        if req.idempotent {
            Some(req.clone())
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryReport {
    pub transient_succeeded: usize,
    pub transient_backend_calls: usize,
    pub transient_clones: usize,
    pub storm_unbounded_calls: usize,
    pub storm_budgeted_calls: usize,
    pub storm_budget_exhausted: usize,
}

pub fn run_retry_and_budget_experiment() -> RetryReport {
    let rt = Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("runtime");

    rt.block_on(async {
        // --- A. 瞬态故障恢复：6 个请求，每个首次失败、重试一次即成功 ---
        let t_calls = Arc::new(AtomicUsize::new(0));
        let t_clones = Arc::new(AtomicUsize::new(0));
        let t_exhausted = Arc::new(AtomicUsize::new(0));
        let mut t_svc = ServiceBuilder::new()
            .retry(BudgetRetryPolicy::new(2, None, t_exhausted))
            .service(FlakyBackend::new(1, Arc::clone(&t_calls)));

        let mut transient_succeeded = 0usize;
        for id in 0..6 {
            let req = TrackedRequest {
                id,
                idempotent: true,
                clone_count: Arc::clone(&t_clones),
            };
            if t_svc.ready().await.unwrap().call(req).await.is_ok() {
                transient_succeeded += 1;
            }
        }

        // --- B. 重试风暴：10 个持续失败请求，对照无预算 vs TpsBudget ---
        let u_calls = Arc::new(AtomicUsize::new(0));
        let u_clones = Arc::new(AtomicUsize::new(0));
        let u_exhausted = Arc::new(AtomicUsize::new(0));
        let mut unbounded_svc = ServiceBuilder::new()
            .retry(BudgetRetryPolicy::new(3, None, u_exhausted))
            .service(FlakyBackend::new(99, Arc::clone(&u_calls)));
        for id in 0..10 {
            let req = TrackedRequest {
                id,
                idempotent: true,
                clone_count: Arc::clone(&u_clones),
            };
            let _ = unbounded_svc.ready().await.unwrap().call(req).await;
        }

        let b_calls = Arc::new(AtomicUsize::new(0));
        let b_clones = Arc::new(AtomicUsize::new(0));
        let b_exhausted = Arc::new(AtomicUsize::new(0));
        let budget = Arc::new(TpsBudget::new(Duration::from_secs(10), 2, 0.1));
        let mut budgeted_svc = ServiceBuilder::new()
            .retry(BudgetRetryPolicy::new(
                3,
                Some(budget),
                Arc::clone(&b_exhausted),
            ))
            .service(FlakyBackend::new(99, Arc::clone(&b_calls)));
        for id in 0..10 {
            let req = TrackedRequest {
                id,
                idempotent: true,
                clone_count: Arc::clone(&b_clones),
            };
            let _ = budgeted_svc.ready().await.unwrap().call(req).await;
        }

        RetryReport {
            transient_succeeded,
            transient_backend_calls: t_calls.load(Ordering::Acquire),
            transient_clones: t_clones.load(Ordering::Acquire),
            storm_unbounded_calls: u_calls.load(Ordering::Acquire),
            storm_budgeted_calls: b_calls.load(Ordering::Acquire),
            storm_budget_exhausted: b_exhausted.load(Ordering::Acquire),
        }
    })
}
