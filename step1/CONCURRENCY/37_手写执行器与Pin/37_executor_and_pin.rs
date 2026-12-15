// 第 37 课示例：手写执行器与 Pin
//
// 结构：① 原理验证 —— Pin::new、pin! 栈上固定、PhantomPinned 退出 Unpin
//       ② 语法演示 —— Task/Waker/队列执行器，3 个任务共 6 次 poll
//       ③ 应用实战 —— 在自写执行器上跑 async 管道
//
// 编译运行（edition 2024，需要 rustc 1.85+）：
//   rustc --edition 2024 -D warnings 37_executor_and_pin.rs -o run.exe && .\run.exe
// 先预测每行输出，再运行对照！

use std::collections::VecDeque;
use std::future::Future;
use std::marker::PhantomPinned;
use std::mem::size_of;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};

// 任务队列：waker 被唤醒时把 Task 重新入队
type Queue = Arc<Mutex<VecDeque<Arc<Task>>>>;

struct Task {
    future: Mutex<Pin<Box<dyn Future<Output = ()> + Send>>>,
    queue: Queue,
}

impl Task {
    fn poll(self: &Arc<Self>) {
        let waker = Waker::from(Arc::clone(self));
        let mut context = Context::from_waker(&waker);
        let mut future = self.future.lock().unwrap();
        let _ = future.as_mut().poll(&mut context);
    }
}

impl Wake for Task {
    fn wake(self: Arc<Self>) {
        let queue = Arc::clone(&self.queue);
        queue.lock().unwrap().push_back(self);
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let queue = Arc::clone(&self.queue);
        queue.lock().unwrap().push_back(Arc::clone(self));
    }
}

struct Executor {
    queue: Queue,
}

impl Executor {
    fn new() -> Self {
        Executor {
            queue: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    fn spawn<F>(&self, future: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let boxed: Pin<Box<dyn Future<Output = ()> + Send>> = Box::pin(future);
        let task = Arc::new(Task {
            future: Mutex::new(boxed),
            queue: Arc::clone(&self.queue),
        });
        self.queue.lock().unwrap().push_back(task);
    }

    fn run(&self) {
        loop {
            let next = self.queue.lock().unwrap().pop_front();
            match next {
                Some(task) => task.poll(),
                None => break,
            }
        }
    }
}

// 每次 poll 递减 remaining；完成时记录 (id, poll 次数)
struct TaskFuture {
    id: usize,
    remaining: usize,
    polls: usize,
    completed: Arc<Mutex<Vec<(usize, usize)>>>,
    total_polls: Arc<AtomicUsize>,
}

impl Future for TaskFuture {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        this.polls += 1;
        this.total_polls.fetch_add(1, Ordering::Relaxed);

        if this.remaining == 0 {
            this.completed.lock().unwrap().push((this.id, this.polls));
            return Poll::Ready(());
        }

        this.remaining -= 1;
        if this.remaining == 0 {
            this.completed.lock().unwrap().push((this.id, this.polls));
            Poll::Ready(())
        } else {
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }
}

// PhantomPinned：让类型不实现 Unpin，pin 之后不能安全移动
struct Pinned {
    value: i32,
    _pin: PhantomPinned,
}

struct NoopWake;

impl Wake for NoopWake {
    fn wake(self: Arc<Self>) {}
}

fn noop_waker() -> Waker {
    Waker::from(Arc::new(NoopWake))
}

async fn fetch(id: u32) -> u32 {
    id * 10
}

async fn parse(value: u32) -> Result<u32, String> {
    if value == 0 {
        Err(String::from("zero"))
    } else {
        Ok(value + 1)
    }
}

async fn process(id: u32) -> Result<u32, String> {
    let raw = fetch(id).await;
    parse(raw).await
}

fn main() {
    println!("===== 1. PRINCIPLES =====");

    // 1.1 Pin::new 要求 Unpin；i32 满足
    let mut value = 5;
    let pinned = Pin::new(&mut value);
    println!("pin_new={}", *pinned);
    // 预测：pin_new=5

    // 1.2 pin! 把 future 固定在栈上，再手动 poll
    let mut future = std::pin::pin!(async { 1 });
    let waker = noop_waker();
    let mut context = Context::from_waker(&waker);
    let output = match future.as_mut().poll(&mut context) {
        Poll::Ready(value) => value,
        Poll::Pending => 0,
    };
    println!("pin_macro={}", output);
    // 预测：pin_macro=1

    // 1.3 PhantomPinned 让类型不实现 Unpin；Pin<Box<_>> 可读字段
    let pinned = Box::pin(Pinned {
        value: 7,
        _pin: PhantomPinned,
    });
    println!(
        "pinned_size={} pinned_value={}",
        size_of::<Pinned>(),
        pinned.as_ref().get_ref().value
    );
    // 预测：pinned_size=4 pinned_value=7

    println!("===== 2. SYNTAX =====");

    // 2.1 任务队列执行器：3 个任务分别需要 1/2/3 次 poll
    let executor = Executor::new();
    let completed = Arc::new(Mutex::new(Vec::new()));
    let total_polls = Arc::new(AtomicUsize::new(0));

    for (id, remaining) in [(1usize, 1usize), (2, 2), (3, 3)] {
        executor.spawn(TaskFuture {
            id,
            remaining,
            polls: 0,
            completed: Arc::clone(&completed),
            total_polls: Arc::clone(&total_polls),
        });
    }
    executor.run();

    let mut entries = completed.lock().unwrap().clone();
    entries.sort_unstable();
    println!("tasks={} completed={:?}", entries.len(), entries);
    // 预测：tasks=3 completed=[(1, 1), (2, 2), (3, 3)]

    println!("polls={}", total_polls.load(Ordering::Relaxed));
    // 预测：polls=6

    println!("===== 3. APPLICATION =====");

    // 3.1 在自写执行器上跑 async 管道
    let executor = Executor::new();
    let result = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&result);
    executor.spawn(async move {
        *slot.lock().unwrap() = Some(process(4).await);
    });
    executor.run();

    let pipeline = result.lock().unwrap().take().unwrap();
    println!("pipeline={:?}", pipeline);
    // 预测：pipeline=Ok(41)
}
