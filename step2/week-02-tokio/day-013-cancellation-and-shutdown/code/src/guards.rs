use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::runtime::Builder;
use tokio::sync::{Notify, oneshot};

#[derive(Debug, Clone, Default)]
pub struct GuardLog {
    events: Arc<Mutex<Vec<String>>>,
}

impl GuardLog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&self, event: impl Into<String>) {
        self.events.lock().unwrap().push(event.into());
    }

    pub fn snapshot(&self) -> Vec<String> {
        self.events.lock().unwrap().clone()
    }
}

/// 在构造与 `Drop` 时写日志，用于观察取消/超时/关闭是否真正释放了挂起在 await 点上的资源。
pub struct DropGuard {
    label: &'static str,
    log: GuardLog,
}

impl DropGuard {
    pub fn new(label: &'static str, log: GuardLog) -> Self {
        log.record(format!("enter:{label}"));
        Self { label, log }
    }
}

impl Drop for DropGuard {
    fn drop(&mut self) {
        self.log.record(format!("drop:{}", self.label));
    }
}

#[derive(Debug)]
pub struct AbortDetachReport {
    pub abort_is_cancelled: bool,
    pub abort_log: Vec<String>,
    pub detach_log: Vec<String>,
    pub timeout_timed_out: bool,
    pub timeout_log: Vec<String>,
}

/// 对照三种取消边界：`abort()`、`drop(JoinHandle)`（不取消）、`tokio::time::timeout`。
pub fn run_abort_vs_detach_experiment() -> AbortDetachReport {
    let rt = Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("build runtime");

    rt.block_on(async {
        // 1. abort(): 在 await 点取消并立刻 drop DropGuard
        let abort_log = GuardLog::new();
        let (entered_tx, entered_rx) = oneshot::channel();
        let abort_log_c = abort_log.clone();
        let abort_handle = tokio::spawn(async move {
            let _guard = DropGuard::new("aborted-task", abort_log_c);
            let _ = entered_tx.send(());
            std::future::pending::<()>().await;
        });
        entered_rx.await.expect("entered");
        abort_handle.abort();
        let abort_is_cancelled = abort_handle.await.expect_err("must cancel").is_cancelled();

        // 2. drop(JoinHandle): detach，任务在放行后正常完成并 drop
        let detach_log = GuardLog::new();
        let (d_entered_tx, d_entered_rx) = oneshot::channel();
        let gate = Arc::new(Notify::new());
        let gate_c = Arc::clone(&gate);
        let finished = Arc::new(Notify::new());
        let finished_c = Arc::clone(&finished);
        let detach_log_c = detach_log.clone();
        let detach_handle = tokio::spawn(async move {
            let _guard = DropGuard::new("detached-task", detach_log_c.clone());
            let _ = d_entered_tx.send(());
            gate_c.notified().await;
            detach_log_c.record("finish:detached-task");
            finished_c.notify_one();
        });
        d_entered_rx.await.expect("detached entered");
        detach_log.record("drop_join_handle");
        drop(detach_handle);
        gate.notify_one();
        finished.notified().await;

        // 3. timeout: 内层 future 在超时瞬间被 drop
        let timeout_log = GuardLog::new();
        let timeout_log_c = timeout_log.clone();
        let res = tokio::time::timeout(Duration::from_millis(20), async move {
            let _guard = DropGuard::new("timed-out-fut", timeout_log_c);
            std::future::pending::<()>().await;
        })
        .await;
        let timeout_timed_out = res.is_err();

        AbortDetachReport {
            abort_is_cancelled,
            abort_log: abort_log.snapshot(),
            detach_log: detach_log.snapshot(),
            timeout_timed_out,
            timeout_log: timeout_log.snapshot(),
        }
    })
}
