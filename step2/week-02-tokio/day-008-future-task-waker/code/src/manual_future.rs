use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// 线程安全事件日志，用于记录 spawn / poll / wake / drop 的确切先后顺序。
#[derive(Debug, Clone, Default)]
pub struct EventLog {
    events: Arc<Mutex<Vec<String>>>,
}

impl EventLog {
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

struct GateState {
    ready: bool,
    waker: Option<Waker>,
    polls: usize,
    value: &'static str,
}

/// 可由外部显式触发唤醒的闸门句柄。
#[derive(Clone)]
pub struct ManualGate {
    state: Arc<Mutex<GateState>>,
    log: EventLog,
}

impl ManualGate {
    pub fn new(value: &'static str, log: EventLog) -> Self {
        Self {
            state: Arc::new(Mutex::new(GateState {
                ready: false,
                waker: None,
                polls: 0,
                value,
            })),
            log,
        }
    }

    pub fn future(&self) -> ManualGateFuture {
        ManualGateFuture {
            state: Arc::clone(&self.state),
            log: self.log.clone(),
        }
    }

    pub fn poll_count(&self) -> usize {
        self.state.lock().unwrap().polls
    }

    /// 标记就绪并取出已注册的 `Waker` 唤醒任务；注意先释放锁再 `wake()`。
    pub fn complete(&self) {
        let waker = {
            let mut st = self.state.lock().unwrap();
            st.ready = true;
            st.waker.take()
        };
        self.log.record("wake_trigger");
        if let Some(w) = waker {
            w.wake();
        }
    }
}

/// 手写 `Future`：展示 `Pending` 时如何用 `Waker::will_wake` 避免多余 clone，
/// 以及任务完成或被 abort 时 `Drop` 何时触发。
pub struct ManualGateFuture {
    state: Arc<Mutex<GateState>>,
    log: EventLog,
}

impl Future for ManualGateFuture {
    type Output = &'static str;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut st = self.state.lock().unwrap();
        st.polls += 1;
        let poll_no = st.polls;

        if st.ready {
            self.log.record(format!("poll#{poll_no} -> Ready"));
            return Poll::Ready(st.value);
        }

        let should_update = match &st.waker {
            Some(existing) => !existing.will_wake(cx.waker()),
            None => true,
        };
        if should_update {
            st.waker = Some(cx.waker().clone());
            self.log.record("waker_updated");
        }
        self.log.record(format!("poll#{poll_no} -> Pending"));
        Poll::Pending
    }
}

impl Drop for ManualGateFuture {
    fn drop(&mut self) {
        let ready = self.state.lock().unwrap().ready;
        self.log.record(format!("future_dropped(ready={ready})"));
    }
}

/// 自唤醒 `Future`：首次 poll 立即调用 `wake_by_ref()` 并返回 `Pending`，
/// 验证运行时不会丢失 poll 期间发生的唤醒，而是重新调度第 2 次 poll。
pub struct YieldOnce {
    yielded: bool,
    log: EventLog,
}

impl YieldOnce {
    pub fn new(log: EventLog) -> Self {
        Self {
            yielded: false,
            log,
        }
    }
}

impl Future for YieldOnce {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if !self.yielded {
            self.yielded = true;
            self.log.record("yield:poll1_wake");
            cx.waker().wake_by_ref();
            Poll::Pending
        } else {
            self.log.record("yield:poll2_ready");
            Poll::Ready(())
        }
    }
}
