// 第 38 课示例：异步组合——join 与 select
//
// 结构：① 原理验证 —— 顺序 await vs join 的 poll 顺序
//       ② 语法演示 —— select 偏差、pending 分支、drop 取消
//       ③ 应用实战 —— join 合并两个请求、select 抢最快结果
//
// 编译运行（edition 2024，需要 rustc 1.85+）：
//   rustc --edition 2024 -D warnings 38_async_join_select.rs -o run.exe && .\run.exe
// 先预测每行输出，再运行对照！

use std::future::{Future, pending, poll_fn};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::thread;

// 单 future 的 block_on（同第 36 课）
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

// 同时轮询两个 future，两者都完成才返回
fn join2<A, B>(first: A, second: B) -> impl Future<Output = (A::Output, B::Output)>
where
    A: Future,
    B: Future,
{
    let mut first = Box::pin(first);
    let mut second = Box::pin(second);
    let mut first_output: Option<A::Output> = None;
    let mut second_output: Option<B::Output> = None;

    poll_fn(move |cx| {
        if first_output.is_none() {
            if let Poll::Ready(value) = first.as_mut().poll(cx) {
                first_output = Some(value);
            }
        }
        if second_output.is_none() {
            if let Poll::Ready(value) = second.as_mut().poll(cx) {
                second_output = Some(value);
            }
        }

        match (first_output.take(), second_output.take()) {
            (Some(first), Some(second)) => Poll::Ready((first, second)),
            (first, second) => {
                first_output = first;
                second_output = second;
                Poll::Pending
            }
        }
    })
}

#[derive(Debug)]
enum Either<A, B> {
    First(A),
    Second(B),
}

// 同时轮询两个 future，先完成者胜出；另一个被 drop（取消）
fn select2<A, B>(first: A, second: B) -> impl Future<Output = Either<A::Output, B::Output>>
where
    A: Future,
    B: Future,
{
    let mut first = Box::pin(first);
    let mut second = Box::pin(second);

    poll_fn(move |cx| {
        if let Poll::Ready(value) = first.as_mut().poll(cx) {
            return Poll::Ready(Either::First(value));
        }
        if let Poll::Ready(value) = second.as_mut().poll(cx) {
            return Poll::Ready(Either::Second(value));
        }
        Poll::Pending
    })
}

// 需要 N 次 poll 才完成；每次 poll 记录名字
struct StepFuture {
    name: &'static str,
    remaining: usize,
    log: Arc<Mutex<Vec<&'static str>>>,
}

impl Future for StepFuture {
    type Output = &'static str;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<&'static str> {
        let this = self.get_mut();
        this.log.lock().unwrap().push(this.name);

        if this.remaining == 0 {
            return Poll::Ready(this.name);
        }
        this.remaining -= 1;
        if this.remaining == 0 {
            Poll::Ready(this.name)
        } else {
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }
}

struct CancelGuard {
    flag: Arc<AtomicBool>,
}

impl Drop for CancelGuard {
    fn drop(&mut self) {
        self.flag.store(true, Ordering::Relaxed);
    }
}

struct Profile {
    name: &'static str,
    age: u32,
}

async fn fetch_name() -> &'static str {
    "alice"
}

async fn fetch_age() -> u32 {
    30
}

async fn fetch_cache() -> &'static str {
    "cache"
}

fn main() {
    println!("===== 1. PRINCIPLES =====");

    // 1.1 顺序 await：第一个完成才轮询第二个
    let log = Arc::new(Mutex::new(Vec::new()));
    let first = StepFuture {
        name: "a",
        remaining: 2,
        log: Arc::clone(&log),
    };
    let second = StepFuture {
        name: "b",
        remaining: 2,
        log: Arc::clone(&log),
    };
    let names = block_on(async move {
        let first_name = first.await;
        let second_name = second.await;
        (first_name, second_name)
    });
    println!(
        "sequential={:?} names=({}, {})",
        log.lock().unwrap().clone(),
        names.0,
        names.1
    );
    // 预测：sequential=["a", "a", "b", "b"] names=(a, b)

    // 1.2 join：每次外层 poll 都轮询两个 future
    let log = Arc::new(Mutex::new(Vec::new()));
    let first = StepFuture {
        name: "a",
        remaining: 2,
        log: Arc::clone(&log),
    };
    let second = StepFuture {
        name: "b",
        remaining: 2,
        log: Arc::clone(&log),
    };
    let (first_name, second_name) = block_on(join2(first, second));
    println!(
        "joined=({}, {}) polls={:?}",
        first_name,
        second_name,
        log.lock().unwrap().clone()
    );
    // 预测：joined=(a, b) polls=["a", "b", "a", "b"]

    println!("===== 2. SYNTAX =====");

    // 2.1 两个都 Ready 时，select 偏向第一个（bias）
    match block_on(select2(async { 1 }, async { 2 })) {
        Either::First(value) => println!("biased=First({})", value),
        Either::Second(value) => println!("biased=Second({})", value),
    }
    // 预测：biased=First(1)

    // 2.2 第一个永远 Pending，第二个胜出
    match block_on(select2(pending::<i32>(), async { 7 })) {
        Either::First(value) => println!("pending=First({})", value),
        Either::Second(value) => println!("pending=Second({})", value),
    }
    // 预测：pending=Second(7)

    // 2.3 select 返回后丢弃输家：future 被 drop，Drop guard 执行
    let cancelled = Arc::new(AtomicBool::new(false));
    let guard = CancelGuard {
        flag: Arc::clone(&cancelled),
    };
    let forever = async move {
        let _guard = guard;
        pending::<()>().await;
    };
    match block_on(select2(forever, async { 7 })) {
        Either::First(()) => println!(
            "cancelled={} result=First",
            cancelled.load(Ordering::Relaxed)
        ),
        Either::Second(value) => println!(
            "cancelled={} result=Second({})",
            cancelled.load(Ordering::Relaxed),
            value
        ),
    }
    // 预测：cancelled=true result=Second(7)

    println!("===== 3. APPLICATION =====");

    // 3.1 join 合并两个独立请求
    let profile = block_on(async {
        let (name, age) = join2(fetch_name(), fetch_age()).await;
        Profile { name, age }
    });
    println!("profile={} {}", profile.name, profile.age);
    // 预测：profile=alice 30

    // 3.2 select 抢最快结果：cache 立即返回，network 永远 pending
    match block_on(select2(fetch_cache(), pending::<&'static str>())) {
        Either::First(value) => println!("race=First({:?})", value),
        Either::Second(value) => println!("race=Second({:?})", value),
    }
    // 预测：race=First("cache")
}
