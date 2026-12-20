use crate::task::{
    MiniJoinError, MiniJoinHandle, STATE_CANCELLED, STATE_COMPLETED, STATE_IDLE, STATE_NOTIFIED,
    STATE_POLLING, STATE_QUEUED, Slot, Task,
};
use crate::timer::{TimerQueue, TimerSleep};
use std::collections::VecDeque;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub struct AtomicStats {
    pub polls: AtomicU64,
    pub wakes: AtomicU64,
    pub aborted: AtomicU64,
    pub panicked: AtomicU64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeStats {
    pub polls: u64,
    pub wakes: u64,
    pub timers_fired: u64,
    pub aborted: u64,
    pub panicked: u64,
}

pub struct Scheduler {
    queue: Mutex<VecDeque<Arc<Task>>>,
    park_lock: Mutex<bool>,
    park_cv: Condvar,
    pub timers: Arc<TimerQueue>,
    pub stats: AtomicStats,
}

impl Scheduler {
    pub fn new() -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
            park_lock: Mutex::new(false),
            park_cv: Condvar::new(),
            timers: Arc::new(TimerQueue::new()),
            stats: AtomicStats::default(),
        }
    }

    pub fn push_task(&self, task: Arc<Task>) {
        self.queue.lock().unwrap().push_back(task);
        self.unpark();
    }

    fn pop_task(&self) -> Option<Arc<Task>> {
        self.queue.lock().unwrap().pop_front()
    }

    pub fn unpark(&self) {
        *self.park_lock.lock().unwrap() = true;
        self.park_cv.notify_one();
    }

    fn park(&self, next_deadline: Option<Instant>) {
        let mut guard = self.park_lock.lock().unwrap();
        if *guard {
            *guard = false;
            return;
        }
        match next_deadline {
            Some(deadline) => {
                let now = Instant::now();
                if deadline > now {
                    let (mut g, _) = self
                        .park_cv
                        .wait_timeout_while(guard, deadline - now, |ready| !*ready)
                        .expect("park wait_timeout");
                    *g = false;
                }
            }
            None => {
                let mut g = self
                    .park_cv
                    .wait_while(guard, |ready| !*ready)
                    .expect("park wait");
                *g = false;
            }
        }
    }

    fn root_waker(self: &Arc<Self>) -> Waker {
        let raw = Arc::into_raw(Arc::clone(self)) as *const ();
        unsafe { Waker::from_raw(RawWaker::new(raw, &ROOT_WAKER_VTABLE)) }
    }
}

impl Default for Scheduler {
    fn default() -> Self {
        Self::new()
    }
}

static ROOT_WAKER_VTABLE: RawWakerVTable =
    RawWakerVTable::new(root_clone, root_wake, root_wake_by_ref, root_drop);

unsafe fn root_clone(ptr: *const ()) -> RawWaker {
    unsafe {
        Arc::increment_strong_count(ptr as *const Scheduler);
    }
    RawWaker::new(ptr, &ROOT_WAKER_VTABLE)
}

unsafe fn root_wake(ptr: *const ()) {
    let sched = unsafe { Arc::from_raw(ptr as *const Scheduler) };
    sched.unpark();
}

unsafe fn root_wake_by_ref(ptr: *const ()) {
    let sched = unsafe { std::mem::ManuallyDrop::new(Arc::from_raw(ptr as *const Scheduler)) };
    sched.unpark();
}

unsafe fn root_drop(ptr: *const ()) {
    unsafe {
        drop(Arc::from_raw(ptr as *const Scheduler));
    }
}

/// 可跨线程共享的任务提交与定时器句柄。
#[derive(Clone)]
pub struct MiniSpawner {
    scheduler: Arc<Scheduler>,
}

impl MiniSpawner {
    pub fn spawn<F>(&self, fut: F) -> MiniJoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        spawn_with_scheduler(&self.scheduler, fut)
    }

    pub fn sleep(&self, duration: Duration) -> TimerSleep {
        TimerSleep::new(duration, Arc::clone(&self.scheduler.timers))
    }
}

fn spawn_with_scheduler<F>(scheduler: &Arc<Scheduler>, fut: F) -> MiniJoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let slot = Arc::new(Mutex::new(Slot::new()));
    let slot_for_cancel = Arc::clone(&slot);
    let slot_for_task = Arc::clone(&slot);
    let sched = Arc::clone(scheduler);

    let wrapped = Box::pin(PanicCatcher {
        fut,
        slot: Some(slot_for_task),
        sched,
    });

    let task = Task::new(wrapped, slot_for_cancel, Arc::clone(scheduler));
    scheduler.push_task(Arc::clone(&task));
    MiniJoinHandle::new(slot, task)
}

/// 最小单线程异步运行时：就绪队列 + 原子状态机防丢唤醒 + 最小堆定时器 + JoinHandle 取消/panic 隔离。
pub struct MiniRuntime {
    scheduler: Arc<Scheduler>,
}

impl MiniRuntime {
    pub fn new() -> Self {
        Self {
            scheduler: Arc::new(Scheduler::new()),
        }
    }

    pub fn spawner(&self) -> MiniSpawner {
        MiniSpawner {
            scheduler: Arc::clone(&self.scheduler),
        }
    }

    pub fn spawn<F>(&self, fut: F) -> MiniJoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        spawn_with_scheduler(&self.scheduler, fut)
    }

    pub fn sleep(&self, duration: Duration) -> TimerSleep {
        TimerSleep::new(duration, Arc::clone(&self.scheduler.timers))
    }

    pub fn stats(&self) -> RuntimeStats {
        RuntimeStats {
            polls: self.scheduler.stats.polls.load(Ordering::Relaxed),
            wakes: self.scheduler.stats.wakes.load(Ordering::Relaxed),
            timers_fired: self.scheduler.timers.fired_count.load(Ordering::Relaxed),
            aborted: self.scheduler.stats.aborted.load(Ordering::Relaxed),
            panicked: self.scheduler.stats.panicked.load(Ordering::Relaxed),
        }
    }

    pub fn block_on<F: Future>(&self, root_fut: F) -> F::Output {
        let mut root_fut = std::pin::pin!(root_fut);
        let root_waker = self.scheduler.root_waker();
        let mut root_cx = Context::from_waker(&root_waker);

        loop {
            // 1. 先驱动到期定时器，把对应任务唤醒入队。
            let _ = self.scheduler.timers.fire_expired(Instant::now());

            // 2. 尝试推进根 future。
            self.scheduler.stats.polls.fetch_add(1, Ordering::Relaxed);
            if let Poll::Ready(val) = root_fut.as_mut().poll(&mut root_cx) {
                return val;
            }

            // 3. 批量执行当前就绪队列里的 spawned 任务（有界批处理防饿死）。
            for _ in 0..64 {
                let Some(task) = self.scheduler.pop_task() else {
                    break;
                };
                self.poll_task(task);
            }

            // 4. 若就绪队列仍非空或已有到期定时器，立刻继续下一轮。
            let next_deadline = self.scheduler.timers.fire_expired(Instant::now());
            if !self.scheduler.queue.lock().unwrap().is_empty() {
                continue;
            }

            self.scheduler.park(next_deadline);
        }
    }

    fn poll_task(&self, task: Arc<Task>) {
        // 仅允许 QUEUED -> POLLING。若已被取消或完成则直接忽略。
        if task
            .state
            .compare_exchange(
                STATE_QUEUED,
                STATE_POLLING,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_err()
        {
            return;
        }

        let Some(mut fut) = task.future.lock().unwrap().take() else {
            return;
        };

        let waker = Arc::clone(&task).into_waker();
        let mut cx = Context::from_waker(&waker);
        self.scheduler.stats.polls.fetch_add(1, Ordering::Relaxed);

        let poll_res = fut.as_mut().poll(&mut cx);

        match poll_res {
            Poll::Ready(()) => {
                task.state.store(STATE_COMPLETED, Ordering::Release);
                drop(fut);
            }
            Poll::Pending => {
                // 检查 poll 期间是否发生过 wake()（NOTIFIED）或 abort()（CANCELLED）。
                let mut cur = task.state.load(Ordering::Acquire);
                loop {
                    match cur {
                        STATE_POLLING => {
                            *task.future.lock().unwrap() = Some(fut);
                            match task.state.compare_exchange_weak(
                                STATE_POLLING,
                                STATE_IDLE,
                                Ordering::AcqRel,
                                Ordering::Acquire,
                            ) {
                                Ok(_) => return,
                                Err(actual) => {
                                    // 状态已变（被并发 wake 或 abort），取回 fut 再决定。
                                    let Some(back) = task.future.lock().unwrap().take() else {
                                        return;
                                    };
                                    fut = back;
                                    cur = actual;
                                }
                            }
                        }
                        STATE_NOTIFIED => {
                            *task.future.lock().unwrap() = Some(fut);
                            match task.state.compare_exchange_weak(
                                STATE_NOTIFIED,
                                STATE_QUEUED,
                                Ordering::AcqRel,
                                Ordering::Acquire,
                            ) {
                                Ok(_) => {
                                    self.scheduler.push_task(task);
                                    return;
                                }
                                Err(actual) => {
                                    let Some(back) = task.future.lock().unwrap().take() else {
                                        return;
                                    };
                                    fut = back;
                                    cur = actual;
                                }
                            }
                        }
                        STATE_CANCELLED => {
                            drop(fut);
                            return;
                        }
                        _ => {
                            drop(fut);
                            return;
                        }
                    }
                }
            }
        }
    }
}

impl Default for MiniRuntime {
    fn default() -> Self {
        Self::new()
    }
}

/// 在每次 `poll` 级别捕获 panic，保证任务 panic 不会中断运行时与其他兄弟任务。
struct PanicCatcher<F: Future> {
    fut: F,
    slot: Option<Arc<Mutex<Slot<F::Output>>>>,
    sched: Arc<Scheduler>,
}

impl<F: Future> Future for PanicCatcher<F> {
    type Output = ();

    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = unsafe { self.get_unchecked_mut() };
        let res = catch_unwind(AssertUnwindSafe(|| {
            let fut = unsafe { std::pin::Pin::new_unchecked(&mut this.fut) };
            fut.poll(cx)
        }));

        match res {
            Ok(Poll::Ready(val)) => {
                if let Some(slot) = this.slot.take() {
                    let waker = slot.lock().unwrap().resolve(Ok(val));
                    if let Some(w) = waker {
                        w.wake();
                    }
                }
                Poll::Ready(())
            }
            Ok(Poll::Pending) => Poll::Pending,
            Err(_) => {
                this.sched.stats.panicked.fetch_add(1, Ordering::Relaxed);
                if let Some(slot) = this.slot.take() {
                    let waker = slot.lock().unwrap().resolve(Err(MiniJoinError::Panicked));
                    if let Some(w) = waker {
                        w.wake();
                    }
                }
                Poll::Ready(())
            }
        }
    }
}
