use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::runtime::Builder;
use tokio::sync::futures::OwnedNotified;
use tokio::sync::{Notify, watch};
use tower::buffer::Buffer;
use tower::{BoxError, Service, ServiceExt};

/// 故意不实现 `Clone` 的慢服务：
/// - `poll_ready` 在 `in_flight == true` 时保存 `OwnedNotified` 并返回 `Pending`，
///   真正把背压传导到 `Buffer` worker 且绝不丢失唤醒
/// - 当 `fail_ready == true` 时 `poll_ready` 返回错误，触发 `Buffer` worker 退出
pub struct SlowGatedService {
    fail_ready: Arc<AtomicBool>,
    in_flight: Arc<AtomicBool>,
    ready_notify: Arc<Notify>,
    pending_ready: Option<Pin<Box<OwnedNotified>>>,
    release_rx: watch::Receiver<usize>,
    started: Arc<Mutex<Vec<u32>>>,
    started_notify: Arc<Notify>,
}

impl SlowGatedService {
    pub fn new(
        fail_ready: Arc<AtomicBool>,
        release_rx: watch::Receiver<usize>,
        started: Arc<Mutex<Vec<u32>>>,
        started_notify: Arc<Notify>,
    ) -> Self {
        Self {
            fail_ready,
            in_flight: Arc::new(AtomicBool::new(false)),
            ready_notify: Arc::new(Notify::new()),
            pending_ready: None,
            release_rx,
            started,
            started_notify,
        }
    }
}

impl Service<u32> for SlowGatedService {
    type Response = u32;
    type Error = &'static str;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        if self.fail_ready.load(Ordering::Acquire) {
            return Poll::Ready(Err("inner-ready-failed"));
        }
        if !self.in_flight.load(Ordering::Acquire) {
            self.pending_ready = None;
            return Poll::Ready(Ok(()));
        }
        let fut = self
            .pending_ready
            .get_or_insert_with(|| Box::pin(Arc::clone(&self.ready_notify).notified_owned()));
        match fut.as_mut().poll(cx) {
            Poll::Pending => {
                if !self.in_flight.load(Ordering::Acquire) {
                    self.pending_ready = None;
                    Poll::Ready(Ok(()))
                } else {
                    Poll::Pending
                }
            }
            Poll::Ready(()) => {
                self.pending_ready = None;
                if self.in_flight.load(Ordering::Acquire) {
                    self.poll_ready(cx)
                } else {
                    Poll::Ready(Ok(()))
                }
            }
        }
    }

    fn call(&mut self, req: u32) -> Self::Future {
        self.in_flight.store(true, Ordering::Release);
        self.started.lock().unwrap().push(req);
        self.started_notify.notify_waiters();
        let mut release_rx = self.release_rx.clone();
        let in_flight = Arc::clone(&self.in_flight);
        let ready_notify = Arc::clone(&self.ready_notify);
        Box::pin(async move {
            let _ = release_rx.wait_for(|&open| open >= req as usize).await;
            in_flight.store(false, Ordering::Release);
            ready_notify.notify_waiters();
            Ok(req * 10)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackpressureReport {
    pub fourth_caller_backpressured: bool,
    pub responses: Vec<u32>,
    pub started_order: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct WorkerExitReport {
    pub first_error: String,
    pub second_error: String,
    pub both_clones_failed: bool,
}

/// 容量 1 的 `Buffer` + 慢服务背压实验：
/// Tower `Buffer` worker 会先 `rx.recv()` 再调 `inner.poll_ready()`，因此实际上可容纳：
/// - 请求 1：已在 `inner.call()` 中执行（`in_flight = true`）
/// - 请求 2：已被 worker 从 channel 取出，正停留在 `inner.poll_ready()` 上等待
/// - 请求 3：占满容量 1 的 channel 队列槽位
/// - 第 4 个调用方的 `poll_ready()` 会被真正背压阻塞
pub fn run_capacity_one_backpressure() -> BackpressureReport {
    let rt = Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("runtime");

    rt.block_on(async {
        let fail_ready = Arc::new(AtomicBool::new(false));
        let (release_tx, release_rx) = watch::channel(0usize);
        let started = Arc::new(Mutex::new(Vec::new()));
        let started_notify = Arc::new(Notify::new());

        let svc = SlowGatedService::new(
            fail_ready,
            release_rx,
            Arc::clone(&started),
            Arc::clone(&started_notify),
        );
        let buf = Buffer::new(svc, 1);
        let mut c1 = buf.clone();
        let mut c2 = buf.clone();
        let mut c3 = buf.clone();
        let mut c4 = buf;

        // 请求 1 进入 inner.call()，将 in_flight 置为 true。
        let h1 = tokio::spawn(c1.ready().await.unwrap().call(1));
        while started.lock().unwrap().is_empty() {
            started_notify.notified().await;
        }

        // 请求 2 被 worker 取出并卡在 inner.poll_ready() 上。
        let h2 = tokio::spawn(c2.ready().await.unwrap().call(2));
        tokio::task::yield_now().await;

        // 请求 3 填满容量为 1 的 channel 缓冲。
        let h3 = tokio::spawn(c3.ready().await.unwrap().call(3));
        tokio::task::yield_now().await;

        // 第 4 个调用方必须被背压挂起。
        let fourth_caller_backpressured =
            tokio::time::timeout(Duration::from_millis(30), c4.ready())
                .await
                .is_err();

        // 按 1 -> 2 -> 3 -> 4 顺序放行并确认最终输出。
        let _ = release_tx.send(1);
        let r1 = h1.await.unwrap().unwrap();

        let h4 = tokio::spawn(
            tokio::time::timeout(Duration::from_secs(1), c4.ready())
                .await
                .expect("c4 should become ready after req1 completes")
                .unwrap()
                .call(4),
        );

        let _ = release_tx.send(2);
        let r2 = h2.await.unwrap().unwrap();
        let _ = release_tx.send(3);
        let r3 = h3.await.unwrap().unwrap();
        let _ = release_tx.send(4);
        let r4 = h4.await.unwrap().unwrap();

        BackpressureReport {
            fourth_caller_backpressured,
            responses: vec![r1, r2, r3, r4],
            started_order: started.lock().unwrap().clone(),
        }
    })
}

/// worker 退出实验：当底层服务的 `poll_ready` 返回错误时，
/// `Buffer` 后台 worker 退出，并把失败传播给所有已克隆的句柄。
pub fn run_worker_exit_experiment() -> WorkerExitReport {
    let rt = Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("runtime");

    rt.block_on(async {
        let fail_ready = Arc::new(AtomicBool::new(true));
        let (_release_tx, release_rx) = watch::channel(0usize);
        let started = Arc::new(Mutex::new(Vec::new()));
        let started_notify = Arc::new(Notify::new());

        let svc = SlowGatedService::new(fail_ready, release_rx, started, started_notify);
        let mut c1 = Buffer::new(svc, 1);
        let mut c2 = c1.clone();

        // 发送第 1 个请求驱动 worker 调用 inner.poll_ready()，观察 worker 退出并向所有 clone 传播错误。
        let err1: BoxError = c1
            .ready()
            .await
            .unwrap()
            .call(1)
            .await
            .expect_err("first call must observe worker exit");
        let err2: BoxError = match c2.ready().await {
            Err(e) => e,
            Ok(_) => panic!("second clone must also observe closed worker"),
        };

        WorkerExitReport {
            first_error: err1.to_string(),
            second_error: err2.to_string(),
            both_clones_failed: true,
        }
    })
}
