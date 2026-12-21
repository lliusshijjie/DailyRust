use std::fmt;
use std::future::{self, Future};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::runtime::Builder;
use tokio::time::{Sleep, sleep};
use tower::{Service, ServiceExt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceError {
    NotReadyContractViolation,
    UpstreamUnavailable(&'static str),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotReadyContractViolation => {
                f.write_str("Service::call invoked before poll_ready returned Ready(Ok(()))")
            }
            Self::UpstreamUnavailable(msg) => write!(f, "upstream unavailable: {msg}"),
        }
    }
}

impl std::error::Error for ServiceError {}

#[derive(Debug, Clone, Default)]
pub struct EventLog {
    events: Arc<Mutex<Vec<String>>>,
}

impl EventLog {
    pub fn record(&self, msg: impl Into<String>) {
        self.events.lock().unwrap().push(msg.into());
    }

    pub fn snapshot(&self) -> Vec<String> {
        self.events.lock().unwrap().clone()
    }
}

/// 延迟就绪服务：
/// - 严格执行 `poll_ready` -> `call` 契约（未武装就调用 `call` 返回 `NotReadyContractViolation`）
/// - `ready_delay` 模拟连接池建连或下游背压，让 `poll_ready` 先返回 `Pending` 再变 `Ready`
/// - `fail_on_ready` 模拟就绪阶段失败（如依赖不可用），验证错误在 `poll_ready` 即被传播
pub struct DelayedReadyService {
    ready_delay: Duration,
    pending_sleep: Option<Pin<Box<Sleep>>>,
    fail_on_ready: bool,
    armed: bool,
    log: EventLog,
}

impl DelayedReadyService {
    pub fn new(ready_delay: Duration, fail_on_ready: bool, log: EventLog) -> Self {
        Self {
            ready_delay,
            pending_sleep: None,
            fail_on_ready,
            armed: false,
            log,
        }
    }
}

impl Service<String> for DelayedReadyService {
    type Response = String;
    type Error = ServiceError;
    type Future = future::Ready<Result<Self::Response, Self::Error>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        if self.fail_on_ready {
            self.log.record("poll_ready:Err");
            return Poll::Ready(Err(ServiceError::UpstreamUnavailable("backend-down")));
        }

        if self.armed {
            return Poll::Ready(Ok(()));
        }

        if !self.ready_delay.is_zero() {
            let fut = self
                .pending_sleep
                .get_or_insert_with(|| Box::pin(sleep(self.ready_delay)));
            match fut.as_mut().poll(cx) {
                Poll::Pending => {
                    self.log.record("poll_ready:Pending");
                    return Poll::Pending;
                }
                Poll::Ready(()) => {
                    self.pending_sleep = None;
                }
            }
        }

        self.armed = true;
        self.log.record("poll_ready:Ok");
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: String) -> Self::Future {
        if !self.armed {
            self.log.record("call:contract_violation");
            return future::ready(Err(ServiceError::NotReadyContractViolation));
        }
        self.armed = false;
        self.log.record(format!("call:{req}"));
        future::ready(Ok(format!("ack:{req}")))
    }
}

fn paused_rt() -> tokio::runtime::Runtime {
    Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .expect("build paused runtime")
}

/// 基线：正确遵循 `ready().await?.call(...)`，观察 Pending -> Ok -> call 顺序。
pub fn run_delayed_ready_baseline() -> (Result<String, ServiceError>, Vec<String>, u64) {
    let rt = paused_rt();
    rt.block_on(async {
        let log = EventLog::default();
        let mut svc = DelayedReadyService::new(Duration::from_millis(25), false, log.clone());
        let start = tokio::time::Instant::now();
        let res = match svc.ready().await {
            Ok(ready_svc) => ready_svc.call("ping".to_string()).await,
            Err(err) => Err(err),
        };
        let elapsed_ms = start.elapsed().as_millis() as u64;
        (res, log.snapshot(), elapsed_ms)
    })
}

/// 反例：跳过 `poll_ready` 直接调用 `call`，立即触发契约错误。
pub fn run_contract_violation() -> (Result<String, ServiceError>, Vec<String>) {
    let rt = paused_rt();
    rt.block_on(async {
        let log = EventLog::default();
        let mut svc = DelayedReadyService::new(Duration::ZERO, false, log.clone());
        let res = svc.call("bad".to_string()).await;
        (res, log.snapshot())
    })
}

/// 验证 `oneshot`：内部先驱动 `poll_ready`，成功则调用 `call`，失败则直接返回就绪错误且绝不调用 `call`。
pub fn run_ready_error_and_oneshot() -> (
    Result<String, ServiceError>,
    Vec<String>,
    Result<String, ServiceError>,
    Vec<String>,
) {
    let rt = paused_rt();
    rt.block_on(async {
        let ok_log = EventLog::default();
        let ok_svc = DelayedReadyService::new(Duration::from_millis(15), false, ok_log.clone());
        let ok_res = ok_svc.oneshot("hello".to_string()).await;

        let err_log = EventLog::default();
        let err_svc = DelayedReadyService::new(Duration::from_millis(15), true, err_log.clone());
        let err_res = err_svc.oneshot("never-called".to_string()).await;

        (ok_res, ok_log.snapshot(), err_res, err_log.snapshot())
    })
}
