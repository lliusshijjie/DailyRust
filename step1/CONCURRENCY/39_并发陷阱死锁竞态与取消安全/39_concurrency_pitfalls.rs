// 第 39 课示例：并发陷阱——死锁、竞态与取消安全
//
// 结构：① 原理验证 —— 丢失更新、循环等待（try_lock 探活）、递归锁、固定锁序
//       ② 语法演示 —— check-then-act 竞态 vs 单临界区修复
//       ③ 应用实战 —— 异步取消：部分读取、提交时机、Drop guard
//
// 编译运行（edition 2024，需要 rustc 1.85+）：
//   rustc --edition 2024 -D warnings 39_concurrency_pitfalls.rs -o run.exe && .\run.exe
// 先预测每行输出，再运行对照！
//
// 说明：死锁用 try_lock 探测，不真的阻塞；真实死锁会让进程挂起。

use std::future::{Future, pending};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, mpsc};
use std::task::{Context, Poll, Wake, Waker};
use std::thread;

struct NoopWake;

impl Wake for NoopWake {
    fn wake(self: Arc<Self>) {}
}

fn noop_waker() -> Waker {
    Waker::from(Arc::new(NoopWake))
}

// 模拟"读了一半但没提交"的不安全取消
struct PartialRead {
    bytes: Arc<AtomicUsize>,
    committed: Arc<AtomicBool>,
}

impl Future for PartialRead {
    type Output = ();

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        this.bytes.fetch_add(1, Ordering::Relaxed);
        let _ = this.committed.load(Ordering::Relaxed);
        Poll::Pending
    }
}

// 只在 Ready 时提交的安全版本
struct SafeRead {
    ready: bool,
    committed: Arc<AtomicBool>,
}

impl Future for SafeRead {
    type Output = ();

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        if this.ready {
            this.committed.store(true, Ordering::Relaxed);
            Poll::Ready(())
        } else {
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

fn main() {
    println!("===== 1. PRINCIPLES =====");

    // 1.1 丢失更新：check-then-act 用 load/store，两个线程都"以为"自己是第一个
    let counter = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(Barrier::new(3));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let counter = Arc::clone(&counter);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            if counter.load(Ordering::SeqCst) == 0 {
                barrier.wait();
                counter.store(1, Ordering::SeqCst);
            } else {
                barrier.wait();
            }
        }));
    }
    barrier.wait();
    for handle in handles {
        handle.join().unwrap();
    }
    println!("lost_update={}", counter.load(Ordering::SeqCst));
    // 预测：lost_update=1

    // 1.2 原子 RMW 修复：fetch_add 不会丢失更新
    let counter = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(Barrier::new(3));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let counter = Arc::clone(&counter);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            counter.fetch_add(1, Ordering::SeqCst);
        }));
    }
    barrier.wait();
    for handle in handles {
        handle.join().unwrap();
    }
    println!("fixed={}", counter.load(Ordering::SeqCst));
    // 预测：fixed=2

    // 1.3 循环等待：主线程持 second，worker 持 first，双方 try_lock 对方都失败
    let first = Arc::new(Mutex::new(1));
    let second = Arc::new(Mutex::new(2));
    let (locked_sender, locked_receiver) = mpsc::channel();
    let (release_sender, release_receiver) = mpsc::channel();
    let second_guard = second.lock().unwrap();

    let worker_first = Arc::clone(&first);
    let worker_second = Arc::clone(&second);
    let worker = thread::spawn(move || {
        let _first_guard = worker_first.lock().unwrap();
        locked_sender.send(()).unwrap();
        release_receiver.recv().unwrap();
        worker_second.try_lock().is_err()
    });

    locked_receiver.recv().unwrap();
    let main_blocked = first.try_lock().is_err();
    release_sender.send(()).unwrap();
    let worker_blocked = worker.join().unwrap();
    drop(second_guard);
    println!(
        "deadlock_risk={} main_blocked={}",
        worker_blocked, main_blocked
    );
    // 预测：deadlock_risk=true main_blocked=true

    // 1.4 同一把锁不可重入：已持有时 try_lock 失败
    let mutex = Mutex::new(0);
    let guard = mutex.lock().unwrap();
    let recursive_blocked = mutex.try_lock().is_err();
    println!("recursive_blocked={}", recursive_blocked);
    // 预测：recursive_blocked=true
    drop(guard);

    // 1.5 固定锁序：所有线程都先 left 再 right，不会形成环
    let left = Arc::new(Mutex::new(0));
    let right = Arc::new(Mutex::new(0));
    let barrier = Arc::new(Barrier::new(3));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let left = Arc::clone(&left);
        let right = Arc::clone(&right);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            let mut left_guard = left.lock().unwrap();
            let mut right_guard = right.lock().unwrap();
            *left_guard += 1;
            *right_guard += 1;
        }));
    }
    barrier.wait();
    for handle in handles {
        handle.join().unwrap();
    }
    println!(
        "ordered={}/{}",
        *left.lock().unwrap(),
        *right.lock().unwrap()
    );
    // 预测：ordered=2/2

    println!("===== 2. SYNTAX =====");

    // 2.1 check-then-act 竞态：检查与插入不在同一个临界区
    let values = Arc::new(Mutex::new(Vec::new()));
    let barrier = Arc::new(Barrier::new(3));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let values = Arc::clone(&values);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            let empty = values.lock().unwrap().is_empty();
            barrier.wait();
            if empty {
                values.lock().unwrap().push(1);
            }
        }));
    }
    barrier.wait();
    for handle in handles {
        handle.join().unwrap();
    }
    println!("check_then_act={}", values.lock().unwrap().len());
    // 预测：check_then_act=2

    // 2.2 修复：把检查与插入放进同一个 guard 作用域
    let values = Arc::new(Mutex::new(Vec::new()));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let values = Arc::clone(&values);
        handles.push(thread::spawn(move || {
            let mut guard = values.lock().unwrap();
            if guard.is_empty() {
                guard.push(1);
            }
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }
    println!("locked_check={}", values.lock().unwrap().len());
    // 预测：locked_check=1

    println!("===== 3. APPLICATION =====");

    // 3.1 不安全取消：poll 一次已经消费一个字节，但没提交
    let bytes = Arc::new(AtomicUsize::new(0));
    let committed = Arc::new(AtomicBool::new(false));
    let waker = noop_waker();
    let mut context = Context::from_waker(&waker);

    let read = PartialRead {
        bytes: Arc::clone(&bytes),
        committed: Arc::clone(&committed),
    };
    let mut read = Box::pin(read);
    let _ = read.as_mut().poll(&mut context);
    drop(read);
    println!(
        "partial_bytes={} committed={}",
        bytes.load(Ordering::Relaxed),
        committed.load(Ordering::Relaxed)
    );
    // 预测：partial_bytes=1 committed=false

    // 3.2 安全版本：只有 Ready 才提交；Pending 被 drop 时什么都不写
    let safe_committed = Arc::new(AtomicBool::new(false));
    let pending_read = SafeRead {
        ready: false,
        committed: Arc::clone(&safe_committed),
    };
    let mut pending_read = Box::pin(pending_read);
    let _ = pending_read.as_mut().poll(&mut context);
    drop(pending_read);

    let ready_committed = Arc::new(AtomicBool::new(false));
    let ready_read = SafeRead {
        ready: true,
        committed: Arc::clone(&ready_committed),
    };
    let mut ready_read = Box::pin(ready_read);
    let _ = ready_read.as_mut().poll(&mut context);

    println!(
        "safe_pending={} safe_ready={}",
        safe_committed.load(Ordering::Relaxed),
        ready_committed.load(Ordering::Relaxed)
    );
    // 预测：safe_pending=false safe_ready=true

    // 3.3 Drop guard：future 被丢弃时执行清理
    let cancelled = Arc::new(AtomicBool::new(false));
    let guard = CancelGuard {
        flag: Arc::clone(&cancelled),
    };
    let forever = async move {
        let _guard = guard;
        pending::<()>().await;
    };
    let mut forever = Box::pin(forever);
    let _ = forever.as_mut().poll(&mut context);
    drop(forever);
    println!("cancelled_guard={}", cancelled.load(Ordering::Relaxed));
    // 预测：cancelled_guard=true
}
