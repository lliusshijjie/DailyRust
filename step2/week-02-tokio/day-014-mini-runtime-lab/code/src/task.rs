use crate::runtime::Scheduler;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

pub const STATE_IDLE: u8 = 0;
pub const STATE_QUEUED: u8 = 1;
pub const STATE_POLLING: u8 = 2;
pub const STATE_NOTIFIED: u8 = 3;
pub const STATE_COMPLETED: u8 = 4;
pub const STATE_CANCELLED: u8 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MiniJoinError {
    Cancelled,
    Panicked,
}

impl fmt::Display for MiniJoinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("task cancelled"),
            Self::Panicked => f.write_str("task panicked"),
        }
    }
}

impl std::error::Error for MiniJoinError {}

pub type BoxFuture = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

pub struct Slot<T> {
    pub result: Option<Result<T, MiniJoinError>>,
    pub join_waker: Option<Waker>,
}

impl<T> Slot<T> {
    pub fn new() -> Self {
        Self {
            result: None,
            join_waker: None,
        }
    }

    pub fn resolve(&mut self, value: Result<T, MiniJoinError>) -> Option<Waker> {
        if self.result.is_none() {
            self.result = Some(value);
            self.join_waker.take()
        } else {
            None
        }
    }
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self::new()
    }
}

pub struct Task {
    pub state: AtomicU8,
    pub future: Mutex<Option<BoxFuture>>,
    cancel_slot: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    pub scheduler: Arc<Scheduler>,
}

impl Task {
    pub fn new<T: Send + 'static>(
        future: BoxFuture,
        slot: Arc<Mutex<Slot<T>>>,
        scheduler: Arc<Scheduler>,
    ) -> Arc<Self> {
        let on_cancel: Box<dyn FnOnce() + Send> = Box::new(move || {
            let waker = slot.lock().unwrap().resolve(Err(MiniJoinError::Cancelled));
            if let Some(w) = waker {
                w.wake();
            }
        });
        Arc::new(Self {
            state: AtomicU8::new(STATE_QUEUED),
            future: Mutex::new(Some(future)),
            cancel_slot: Mutex::new(Some(on_cancel)),
            scheduler,
        })
    }

    /// 原子唤醒状态机：
    /// - `IDLE -> QUEUED`：入队并唤醒 parker
    /// - `POLLING -> NOTIFIED`：不立刻入队，等本次 poll 返回 Pending 后由执行器立即重入队
    /// - 其他状态：幂等忽略，避免重复入队或唤醒已结束任务
    pub fn wake_by_arc(self: &Arc<Self>) {
        self.scheduler.stats.wakes.fetch_add(1, Ordering::Relaxed);
        let mut cur = self.state.load(Ordering::Acquire);
        loop {
            match cur {
                STATE_IDLE => {
                    match self.state.compare_exchange_weak(
                        STATE_IDLE,
                        STATE_QUEUED,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    ) {
                        Ok(_) => {
                            self.scheduler.push_task(Arc::clone(self));
                            return;
                        }
                        Err(actual) => cur = actual,
                    }
                }
                STATE_POLLING => {
                    match self.state.compare_exchange_weak(
                        STATE_POLLING,
                        STATE_NOTIFIED,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    ) {
                        Ok(_) => return,
                        Err(actual) => cur = actual,
                    }
                }
                STATE_QUEUED | STATE_NOTIFIED | STATE_COMPLETED | STATE_CANCELLED => return,
                _ => unreachable!("invalid task state: {cur}"),
            }
        }
    }

    pub fn abort(self: &Arc<Self>) {
        let prev = self.state.load(Ordering::Acquire);
        if prev == STATE_COMPLETED || prev == STATE_CANCELLED {
            return;
        }
        let prev = self.state.swap(STATE_CANCELLED, Ordering::AcqRel);
        if prev == STATE_COMPLETED || prev == STATE_CANCELLED {
            return;
        }
        self.scheduler.stats.aborted.fetch_add(1, Ordering::Relaxed);
        // 先释放锁再 drop future，确保 DropGuard 不会在锁内执行。
        let dropped = self.future.lock().unwrap().take();
        drop(dropped);
        if let Some(cancel_fn) = self.cancel_slot.lock().unwrap().take() {
            cancel_fn();
        }
    }

    pub fn into_waker(self: Arc<Self>) -> Waker {
        let raw = Arc::into_raw(self) as *const ();
        unsafe { Waker::from_raw(RawWaker::new(raw, &TASK_WAKER_VTABLE)) }
    }
}

static TASK_WAKER_VTABLE: RawWakerVTable =
    RawWakerVTable::new(waker_clone, waker_wake, waker_wake_by_ref, waker_drop);

unsafe fn waker_clone(ptr: *const ()) -> RawWaker {
    unsafe {
        Arc::increment_strong_count(ptr as *const Task);
    }
    RawWaker::new(ptr, &TASK_WAKER_VTABLE)
}

unsafe fn waker_wake(ptr: *const ()) {
    let task = unsafe { Arc::from_raw(ptr as *const Task) };
    task.wake_by_arc();
}

unsafe fn waker_wake_by_ref(ptr: *const ()) {
    let task = unsafe { std::mem::ManuallyDrop::new(Arc::from_raw(ptr as *const Task)) };
    task.wake_by_arc();
}

unsafe fn waker_drop(ptr: *const ()) {
    unsafe {
        drop(Arc::from_raw(ptr as *const Task));
    }
}

/// 与 Tokio 一致：丢弃 `MiniJoinHandle` 只会 detach 任务，不会取消它；
/// 显式调用 `abort()` 才会取消并立即释放任务 future。
pub struct MiniJoinHandle<T> {
    slot: Arc<Mutex<Slot<T>>>,
    task: Arc<Task>,
}

impl<T> MiniJoinHandle<T> {
    pub fn new(slot: Arc<Mutex<Slot<T>>>, task: Arc<Task>) -> Self {
        Self { slot, task }
    }

    pub fn abort(&self) {
        self.task.abort();
    }
}

impl<T> Future for MiniJoinHandle<T> {
    type Output = Result<T, MiniJoinError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = self.slot.lock().unwrap();
        if let Some(res) = slot.result.take() {
            return Poll::Ready(res);
        }
        slot.join_waker = Some(cx.waker().clone());
        Poll::Pending
    }
}
