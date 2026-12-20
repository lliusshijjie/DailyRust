use crate::manual_future::{EventLog, ManualGate, YieldOnce};
use std::sync::Arc;
use tokio::runtime::Runtime;
use tokio::sync::Notify;

/// 场景 1：正常 spawn -> poll#1(Pending) -> wake -> poll#2(Ready) -> drop(ready=true)。
pub fn run_manual_waker_trace(rt: &Runtime) -> (&'static str, Vec<String>) {
    let log = EventLog::new();
    let gate = ManualGate::new("done", log.clone());
    let fut = gate.future();
    let polled_once = Arc::new(Notify::new());
    let polled_once_tx = Arc::clone(&polled_once);

    log.record("spawn");
    let handle = rt.spawn(async move {
        polled_once_tx.notify_one();
        fut.await
    });

    let trigger_gate = gate.clone();
    let output = rt.block_on(async move {
        polled_once.notified().await;
        // 让出一次调度使目标任务完成首次 poll 并注册 waker。
        while trigger_gate.poll_count() == 0 {
            tokio::task::yield_now().await;
        }
        trigger_gate.complete();
        handle.await.expect("manual gate task should finish")
    });

    (output, log.snapshot())
}

/// 场景 2：丢弃 `JoinHandle` 不会取消任务（detach 语义），任务仍会完成并析构。
pub fn run_detach_on_drop_trace(rt: &Runtime) -> Vec<String> {
    let log = EventLog::new();
    let gate = ManualGate::new("detached", log.clone());
    let fut = gate.future();
    let finished = Arc::new(Notify::new());
    let finished_tx = Arc::clone(&finished);

    log.record("spawn");
    let handle = rt.spawn(async move {
        let _val = fut.await;
        finished_tx.notify_one();
    });

    let log_c = log.clone();
    rt.block_on(async move {
        while gate.poll_count() == 0 {
            tokio::task::yield_now().await;
        }
        log_c.record("join_handle_dropped");
        drop(handle);
        gate.complete();
        finished.notified().await;
    });

    log.snapshot()
}

/// 场景 3：调用 `JoinHandle::abort()` 取消任务，`Future::drop` 以 `ready=false` 执行，
/// `handle.await` 返回 `is_cancelled() == true` 的 `JoinError`。
pub fn run_abort_trace(rt: &Runtime) -> (bool, Vec<String>) {
    let log = EventLog::new();
    let gate = ManualGate::new("never-ready", log.clone());
    let fut = gate.future();

    log.record("spawn");
    let handle = rt.spawn(fut);

    let log_c = log.clone();
    let is_cancelled = rt.block_on(async move {
        while gate.poll_count() == 0 {
            tokio::task::yield_now().await;
        }
        log_c.record("abort_called");
        handle.abort();
        let err = handle.await.expect_err("aborted task must return JoinError");
        err.is_cancelled()
    });

    (is_cancelled, log.snapshot())
}

/// 场景 4：自唤醒 `YieldOnce` 演示 poll 期间调用 `wake_by_ref` 不会丢失唤醒。
pub fn run_yield_once_trace(rt: &Runtime) -> Vec<String> {
    let log = EventLog::new();
    let yield_fut = YieldOnce::new(log.clone());
    rt.block_on(async move {
        yield_fut.await;
    });
    log.snapshot()
}
