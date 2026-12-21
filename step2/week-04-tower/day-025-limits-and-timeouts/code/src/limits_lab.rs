use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::runtime::Builder;
use tokio::sync::{Notify, watch};
use tokio::time::{Instant, sleep};
use tower::limit::ConcurrencyLimit;
use tower::load_shed::error::Overloaded;
use tower::timeout::error::Elapsed;
use tower::{BoxError, Service, ServiceBuilder, ServiceExt};

/// 可控延迟服务：用于并发上限排队、load-shed 拒绝以及超时释放许可实验。
#[derive(Clone)]
struct GatedService {
    release_rx: watch::Receiver<usize>,
    started: Arc<Mutex<Vec<u32>>>,
    started_notify: Arc<Notify>,
}

impl Service<u32> for GatedService {
    type Response = u32;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: u32) -> Self::Future {
        self.started.lock().unwrap().push(req);
        self.started_notify.notify_waiters();
        let mut release_rx = self.release_rx.clone();
        Box::pin(async move {
            let _ = release_rx.wait_for(|&open_up_to| open_up_to >= req as usize).await;
            Ok(req)
        })
    }
}

/// 按请求体决定耗时的服务：用于虚拟时钟下验证 `timeout` 取消后归还并发许可。
#[derive(Clone)]
struct TimedService;

impl Service<Duration> for TimedService {
    type Response = u64;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, delay: Duration) -> Self::Future {
        Box::pin(async move {
            sleep(delay).await;
            Ok(delay.as_millis() as u64)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueVsShedReport {
    pub queued_waited: bool,
    pub queued_third_ok: bool,
    pub shed_rejected_overloaded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeoutPermitReport {
    pub slow_timed_out_count: usize,
    pub recovered_fast_calls: usize,
    pub elapsed_ms: u64,
}

/// 1. 对比 `ConcurrencyLimit(2)` 的“排队等待”与叠加 `LoadShed` 后的“立即过载拒绝”。
pub fn run_concurrency_queue_vs_load_shed() -> QueueVsShedReport {
    let rt = Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("runtime");

    rt.block_on(async {
        // --- A. 排队模式 ---
        let (release_q_tx, release_q_rx) = watch::channel(0usize);
        let started_q = Arc::new(Mutex::new(Vec::new()));
        let notify_q = Arc::new(Notify::new());
        let mut q_svc = ConcurrencyLimit::new(
            GatedService {
                release_rx: release_q_rx,
                started: Arc::clone(&started_q),
                started_notify: Arc::clone(&notify_q),
            },
            2,
        );

        let f1 = q_svc.ready().await.unwrap().call(1);
        let f2 = q_svc.ready().await.unwrap().call(2);
        let h1 = tokio::spawn(f1);
        let h2 = tokio::spawn(f2);
        while started_q.lock().unwrap().len() < 2 {
            notify_q.notified().await;
        }

        // 2 个许可全被占满：第 3 次 ready() 挂起等待。
        let queued_waited = tokio::time::timeout(Duration::from_millis(25), q_svc.ready())
            .await
            .is_err();

        // 精确放行请求 1，第 3 个请求即可进入执行并成功。
        let _ = release_q_tx.send(1);
        let _ = h1.await.unwrap().unwrap();
        let f3 = q_svc.ready().await.unwrap().call(3);
        let h3 = tokio::spawn(f3);
        while started_q.lock().unwrap().len() < 3 {
            notify_q.notified().await;
        }
        let _ = release_q_tx.send(3);
        let _ = h2.await.unwrap().unwrap();
        let queued_third_ok = h3.await.unwrap().is_ok();

        // --- B. LoadShed 模式 ---
        let (release_s_tx, release_s_rx) = watch::channel(0usize);
        let started_s = Arc::new(Mutex::new(Vec::new()));
        let notify_s = Arc::new(Notify::new());
        let mut shed_svc = ServiceBuilder::new()
            .load_shed()
            .concurrency_limit(2)
            .service(GatedService {
                release_rx: release_s_rx,
                started: Arc::clone(&started_s),
                started_notify: Arc::clone(&notify_s),
            });

        let sf1 = shed_svc.ready().await.unwrap().call(1);
        let sf2 = shed_svc.ready().await.unwrap().call(2);
        let sh1 = tokio::spawn(sf1);
        let sh2 = tokio::spawn(sf2);
        while started_s.lock().unwrap().len() < 2 {
            notify_s.notified().await;
        }

        // 第 3 次请求直接返回 Overloaded，不排队等待。
        let err = shed_svc
            .ready()
            .await
            .unwrap()
            .call(3)
            .await
            .expect_err("3rd call should be load-shed");
        let shed_rejected_overloaded = err.is::<Overloaded>();

        let _ = release_s_tx.send(3);
        let _ = sh1.await.unwrap().unwrap();
        let _ = sh2.await.unwrap().unwrap();

        QueueVsShedReport {
            queued_waited,
            queued_third_ok,
            shed_rejected_overloaded,
        }
    })
}

/// 2. 超时取消归还并发许可（虚拟时钟）：
///    先让 2 个慢请求（200ms）占满 2 个并发槽并在 50ms 处超时被 drop，
///    随后立刻发起 2 个快请求（5ms），验证许可已全部归还且能正常完成。
pub fn run_timeout_releases_permits() -> TimeoutPermitReport {
    let rt = Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .expect("paused runtime");

    rt.block_on(async {
        let start = Instant::now();
        let mut svc = ServiceBuilder::new()
            .timeout(Duration::from_millis(50))
            .concurrency_limit(2)
            .service(TimedService);

        let slow1 = svc.ready().await.unwrap().call(Duration::from_millis(200));
        let slow2 = svc.ready().await.unwrap().call(Duration::from_millis(200));
        let (r1, r2) = tokio::join!(slow1, slow2);
        let slow_timed_out_count = [r1, r2]
            .into_iter()
            .filter(|r| matches!(r, Err(e) if e.is::<Elapsed>()))
            .count();

        let fast1 = svc.ready().await.unwrap().call(Duration::from_millis(5));
        let fast2 = svc.ready().await.unwrap().call(Duration::from_millis(5));
        let (f1, f2) = tokio::join!(fast1, fast2);
        let recovered_fast_calls = [f1, f2].into_iter().filter(|r| r.is_ok()).count();

        TimeoutPermitReport {
            slow_timed_out_count,
            recovered_fast_calls,
            elapsed_ms: start.elapsed().as_millis() as u64,
        }
    })
}

/// 3. 速率限制（虚拟时钟）：每 100ms 允许 2 个请求，连续调用 4 次的时间戳为 `[0, 0, 100, 100]`。
pub fn run_rate_limit_schedule() -> Vec<u64> {
    let rt = Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .expect("paused runtime");

    rt.block_on(async {
        let start = Instant::now();
        let mut svc = ServiceBuilder::new()
            .rate_limit(2, Duration::from_millis(100))
            .service(TimedService);

        let mut timestamps = Vec::with_capacity(4);
        for _ in 0..4 {
            svc.ready().await.unwrap().call(Duration::ZERO).await.unwrap();
            timestamps.push(start.elapsed().as_millis() as u64);
        }
        timestamps
    })
}
