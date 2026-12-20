use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

struct TimerEntry {
    deadline: Instant,
    id: u64,
    waker: Waker,
}

impl PartialEq for TimerEntry {
    fn eq(&self, other: &Self) -> bool {
        self.deadline == other.deadline && self.id == other.id
    }
}

impl Eq for TimerEntry {}

impl PartialOrd for TimerEntry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for TimerEntry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.deadline
            .cmp(&other.deadline)
            .then_with(|| self.id.cmp(&other.id))
    }
}

/// 最小堆定时器队列：唤醒所有已到期条目并返回下一个最近的截止时间，
/// 让运行时可以用 `Condvar::wait_timeout` 精确休眠而不是忙轮询。
pub struct TimerQueue {
    heap: Mutex<BinaryHeap<Reverse<TimerEntry>>>,
    next_id: AtomicU64,
    pub fired_count: AtomicU64,
}

impl TimerQueue {
    pub fn new() -> Self {
        Self {
            heap: Mutex::new(BinaryHeap::new()),
            next_id: AtomicU64::new(1),
            fired_count: AtomicU64::new(0),
        }
    }

    pub fn register(&self, deadline: Instant, waker: Waker) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.heap.lock().unwrap().push(Reverse(TimerEntry {
            deadline,
            id,
            waker,
        }));
    }

    pub fn fire_expired(&self, now: Instant) -> Option<Instant> {
        let mut to_wake = Vec::new();
        let next_deadline = {
            let mut heap = self.heap.lock().unwrap();
            while let Some(Reverse(top)) = heap.peek() {
                if top.deadline <= now {
                    to_wake.push(heap.pop().unwrap().0.waker);
                } else {
                    break;
                }
            }
            heap.peek().map(|Reverse(e)| e.deadline)
        };

        let count = to_wake.len() as u64;
        if count > 0 {
            self.fired_count.fetch_add(count, Ordering::Relaxed);
            for w in to_wake {
                w.wake();
            }
        }
        next_deadline
    }
}

impl Default for TimerQueue {
    fn default() -> Self {
        Self::new()
    }
}

pub struct TimerSleep {
    deadline: Instant,
    registered_waker: Option<Waker>,
    timers: Arc<TimerQueue>,
}

impl TimerSleep {
    pub fn new(duration: Duration, timers: Arc<TimerQueue>) -> Self {
        Self {
            deadline: Instant::now() + duration,
            registered_waker: None,
            timers,
        }
    }
}

impl Future for TimerSleep {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if Instant::now() >= self.deadline {
            return Poll::Ready(());
        }
        let needs_reg = match &self.registered_waker {
            Some(existing) => !existing.will_wake(cx.waker()),
            None => true,
        };
        if needs_reg {
            let w = cx.waker().clone();
            self.timers.register(self.deadline, w.clone());
            self.registered_waker = Some(w);
        }
        Poll::Pending
    }
}
