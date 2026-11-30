// 第 36 课示例：async/await 与 Future 的本质
//
// 结构：① 原理验证 —— 手写 Future、block_on 执行器、async 惰性、async fn
//       ② 语法演示 —— .await 管道、async move、Box::pin 的 trait 对象、poll_fn
//       ③ 应用实战 —— 顺序异步管道、drop 取消
//
// 编译运行（edition 2024，需要 rustc 1.85+）：
//   rustc --edition 2024 -D warnings 36_async_await_future.rs -o run.exe && .\run.exe
// 先预测每行输出，再运行对照！

use std::cell::Cell;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Wake, Waker};
use std::thread;

// 最小 block_on：poll 到 Ready；Pending 时 park，waker 负责 unpark
struct ThreadWaker(thread::Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = Box::pin(future);
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = Context::from_waker(&waker);

    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

// 手写 Future：每次 poll 递减，第三次 poll 返回 Ready
struct Countdown {
    remaining: u32,
    polls: Arc<AtomicUsize>,
}

impl Future for Countdown {
    type Output = usize;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<usize> {
        let this = self.get_mut();
        this.polls.fetch_add(1, Ordering::Relaxed);

        if this.remaining == 0 {
            return Poll::Ready(this.polls.load(Ordering::Relaxed));
        }

        this.remaining -= 1;
        if this.remaining == 0 {
            Poll::Ready(this.polls.load(Ordering::Relaxed))
        } else {
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }
}

async fn add_async(left: i32, right: i32) -> i32 {
    left + right
}

async fn double(value: i32) -> i32 {
    value * 2
}

async fn pipeline(value: i32) -> i32 {
    double(value).await + 1
}

async fn fetch(id: u32) -> u32 {
    id * 10
}

async fn parse(value: u32) -> Result<u32, String> {
    if value == 0 {
        Err(String::from("zero is not allowed"))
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

    // 1.1 手写 Future：block_on 驱动 poll，直到 Ready
    let polls = Arc::new(AtomicUsize::new(0));
    let countdown = Countdown {
        remaining: 3,
        polls: Arc::clone(&polls),
    };
    let value = block_on(countdown);
    println!(
        "countdown={} polls={}",
        value,
        polls.load(Ordering::Relaxed)
    );
    // 预测：countdown=3 polls=3

    // 1.2 async 块是惰性的：创建 future 不执行，poll 才执行
    let flag = Cell::new(false);
    let lazy = async {
        flag.set(true);
        7
    };
    println!("lazy_before={}", flag.get());
    // 预测：lazy_before=false
    let value = block_on(lazy);
    println!("lazy_after={} value={}", flag.get(), value);
    // 预测：lazy_after=true value=7

    // 1.3 async fn 返回 impl Future，调用时同样不执行
    println!("add_async={}", block_on(add_async(1, 2)));
    // 预测：add_async=3

    println!("===== 2. SYNTAX =====");

    // 2.1 .await：暂停当前 future，把控制权交回执行器
    println!("pipeline={}", block_on(pipeline(10)));
    // 预测：pipeline=21

    // 2.2 async move：把 String 的所有权移入 future
    let text = String::from("hello");
    println!("moved_len={}", block_on(async move { text.len() }));
    // 预测：moved_len=5

    // 2.3 Box::pin：把 future 变成可动态分发的 trait 对象
    let boxed: Pin<Box<dyn Future<Output = i32>>> = Box::pin(async { 9 });
    println!("boxed={}", block_on(boxed));
    // 预测：boxed=9

    // 2.4 poll_fn：把一个 poll 函数变成 Future
    let mut attempts = 0;
    let value = block_on(poll_fn(|cx| {
        attempts += 1;
        if attempts < 3 {
            cx.waker().wake_by_ref();
            Poll::Pending
        } else {
            Poll::Ready(11)
        }
    }));
    println!("poll_fn={}", value);
    // 预测：poll_fn=11

    println!("===== 3. APPLICATION =====");

    // 3.1 顺序异步管道：fetch -> parse
    println!("process={:?}", block_on(process(4)));
    // 预测：process=Ok(41)

    // 3.2 取消：drop 一个尚未 poll 的 future，不会产生副作用
    let touched = Cell::new(false);
    let cancelled = async {
        touched.set(true);
        1
    };
    drop(cancelled);
    println!("dropped={}", !touched.get());
    // 预测：dropped=true
}
