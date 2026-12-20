use crate::runtime::MiniRuntime;
use crate::task::MiniJoinError;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::thread;
use std::time::Duration;
use tokio::runtime::Builder;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComparisonRow {
    pub scenario: &'static str,
    pub mini_result: String,
    pub tokio_result: String,
    pub matched: bool,
}

struct DropFlag {
    label: &'static str,
    log: Arc<Mutex<Vec<String>>>,
}

impl Drop for DropFlag {
    fn drop(&mut self) {
        self.log.lock().unwrap().push(format!("drop:{}", self.label));
    }
}

/// 跨线程唤醒竞态 future：在首次 poll 里把 `Waker` 交给新线程立即唤醒，
/// 紧接着在原线程返回 `Pending`——检验运行时原子状态机是否会丢失唤醒。
struct WakeRaceFuture {
    ready: Arc<AtomicBool>,
    spawned: bool,
}

impl Future for WakeRaceFuture {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if self.ready.load(Ordering::Acquire) {
            return Poll::Ready(());
        }
        if !self.spawned {
            self.spawned = true;
            let ready = Arc::clone(&self.ready);
            let waker = cx.waker().clone();
            thread::spawn(move || {
                ready.store(true, Ordering::Release);
                waker.wake();
            });
        }
        Poll::Pending
    }
}

pub fn run_all_comparisons() -> Vec<ComparisonRow> {
    let mut rows = Vec::new();

    // 1. 定时器顺序（30ms / 10ms / 20ms）
    let mini_order = {
        let rt = MiniRuntime::new();
        let order = Arc::new(Mutex::new(Vec::new()));
        rt.block_on(async {
            let mut hs = Vec::new();
            for ms in [30u64, 10, 20] {
                let o = Arc::clone(&order);
                let s = rt.sleep(Duration::from_millis(ms));
                hs.push(rt.spawn(async move {
                    s.await;
                    o.lock().unwrap().push(ms);
                }));
            }
            for h in hs {
                let _ = h.await;
            }
        });
        format!("{:?}", *order.lock().unwrap())
    };
    let tokio_order = {
        let rt = Builder::new_current_thread().enable_time().build().unwrap();
        let order = Arc::new(Mutex::new(Vec::new()));
        rt.block_on(async {
            let mut hs = Vec::new();
            for ms in [30u64, 10, 20] {
                let o = Arc::clone(&order);
                hs.push(tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(ms)).await;
                    o.lock().unwrap().push(ms);
                }));
            }
            for h in hs {
                let _ = h.await;
            }
        });
        format!("{:?}", *order.lock().unwrap())
    };
    rows.push(ComparisonRow {
        scenario: "timer order (30/10/20ms)",
        matched: mini_order == tokio_order,
        mini_result: mini_order,
        tokio_result: tokio_order,
    });

    // 2. 50 轮跨线程唤醒竞态不丢唤醒（在 spawned task 上执行，直接压测 Task 状态机）
    let mini_race = {
        let rt = MiniRuntime::new();
        let done = rt.block_on(async {
            let mut ok = 0usize;
            for _ in 0..50 {
                let f = WakeRaceFuture {
                    ready: Arc::new(AtomicBool::new(false)),
                    spawned: false,
                };
                rt.spawn(f).await.unwrap();
                ok += 1;
            }
            ok
        });
        format!("completed={done}")
    };
    let tokio_race = {
        let rt = Builder::new_current_thread().enable_time().build().unwrap();
        let done = rt.block_on(async {
            let mut ok = 0usize;
            for _ in 0..50 {
                let f = WakeRaceFuture {
                    ready: Arc::new(AtomicBool::new(false)),
                    spawned: false,
                };
                tokio::spawn(f).await.unwrap();
                ok += 1;
            }
            ok
        });
        format!("completed={done}")
    };
    rows.push(ComparisonRow {
        scenario: "50x cross-thread wake race",
        matched: mini_race == tokio_race,
        mini_result: mini_race,
        tokio_result: tokio_race,
    });

    // 3. abort() 取消并运行 DropGuard（先等待任务进入 await 点构造 DropFlag）
    let mini_abort = {
        let rt = MiniRuntime::new();
        let log = Arc::new(Mutex::new(Vec::new()));
        let entered = Arc::new(AtomicBool::new(false));
        let log_c = Arc::clone(&log);
        let entered_c = Arc::clone(&entered);
        let res = rt.block_on(async {
            let h = rt.spawn(async move {
                let _g = DropFlag {
                    label: "t",
                    log: log_c,
                };
                entered_c.store(true, Ordering::Release);
                std::future::pending::<()>().await;
            });
            while !entered.load(Ordering::Acquire) {
                rt.sleep(Duration::from_millis(1)).await;
            }
            h.abort();
            h.await
        });
        format!(
            "cancelled={} drops={:?}",
            res == Err(MiniJoinError::Cancelled),
            *log.lock().unwrap()
        )
    };
    let tokio_abort = {
        let rt = Builder::new_current_thread().enable_time().build().unwrap();
        let log = Arc::new(Mutex::new(Vec::new()));
        let entered = Arc::new(AtomicBool::new(false));
        let log_c = Arc::clone(&log);
        let entered_c = Arc::clone(&entered);
        let res = rt.block_on(async {
            let h = tokio::spawn(async move {
                let _g = DropFlag {
                    label: "t",
                    log: log_c,
                };
                entered_c.store(true, Ordering::Release);
                std::future::pending::<()>().await;
            });
            while !entered.load(Ordering::Acquire) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            h.abort();
            h.await
        });
        format!(
            "cancelled={} drops={:?}",
            res.expect_err("must cancel").is_cancelled(),
            *log.lock().unwrap()
        )
    };
    rows.push(ComparisonRow {
        scenario: "abort runs DropGuard",
        matched: mini_abort == tokio_abort,
        mini_result: mini_abort,
        tokio_result: tokio_abort,
    });

    // 4. drop(JoinHandle) 保持 detach 语义
    let mini_detach = {
        let rt = MiniRuntime::new();
        let flag = Arc::new(AtomicBool::new(false));
        let flag_c = Arc::clone(&flag);
        rt.block_on(async {
            let h = rt.spawn(async move {
                flag_c.store(true, Ordering::Release);
            });
            drop(h);
            rt.sleep(Duration::from_millis(15)).await;
        });
        format!("ran={}", flag.load(Ordering::Acquire))
    };
    let tokio_detach = {
        let rt = Builder::new_current_thread().enable_time().build().unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        let flag_c = Arc::clone(&flag);
        rt.block_on(async {
            let h = tokio::spawn(async move {
                flag_c.store(true, Ordering::Release);
            });
            drop(h);
            tokio::time::sleep(Duration::from_millis(15)).await;
        });
        format!("ran={}", flag.load(Ordering::Acquire))
    };
    rows.push(ComparisonRow {
        scenario: "drop(JoinHandle) detaches",
        matched: mini_detach == tokio_detach,
        mini_result: mini_detach,
        tokio_result: tokio_detach,
    });

    // 5. 任务 panic 被隔离为 JoinError，兄弟任务继续完成
    let mini_panic = {
        let rt = MiniRuntime::new();
        let (p, s) = rt.block_on(async {
            let bad = rt.spawn(async {
                panic!("boom");
            });
            let good = rt.spawn(async { 7u32 });
            (bad.await, good.await)
        });
        format!(
            "panic_isolated={} sibling={:?}",
            p == Err(MiniJoinError::Panicked),
            s.ok()
        )
    };
    let tokio_panic = {
        let rt = Builder::new_current_thread().enable_time().build().unwrap();
        let (p, s) = rt.block_on(async {
            let bad = tokio::spawn(async {
                panic!("boom");
            });
            let good = tokio::spawn(async { 7u32 });
            (bad.await, good.await)
        });
        format!(
            "panic_isolated={} sibling={:?}",
            p.expect_err("must panic").is_panic(),
            s.ok()
        )
    };
    rows.push(ComparisonRow {
        scenario: "panic isolated from sibling",
        matched: mini_panic == tokio_panic,
        mini_result: mini_panic,
        tokio_result: tokio_panic,
    });

    rows
}
