use crate::guards::{DropGuard, GuardLog};
use std::time::Duration;
use tokio::runtime::Builder;
use tokio::sync::oneshot;

/// 演示 `Runtime::shutdown_timeout` 会取消仍在 await 点挂起的异步任务，
/// 并确保其 `DropGuard` 的析构函数被执行。
pub fn run_runtime_shutdown_experiment() -> Vec<String> {
    let rt = Builder::new_multi_thread()
        .worker_threads(1)
        .enable_time()
        .build()
        .expect("build runtime");

    let log = GuardLog::new();
    let (entered_tx, entered_rx) = oneshot::channel();
    let log_c = log.clone();

    rt.spawn(async move {
        let _guard = DropGuard::new("async-svc", log_c);
        let _ = entered_tx.send(());
        std::future::pending::<()>().await;
    });

    rt.block_on(async move {
        entered_rx.await.expect("async-svc started");
    });

    log.record("call:shutdown_timeout");
    rt.shutdown_timeout(Duration::from_millis(50));
    log.snapshot()
}
