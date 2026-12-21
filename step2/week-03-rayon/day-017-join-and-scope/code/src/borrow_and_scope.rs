use rayon::ThreadPool;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

struct DropGuard {
    label: &'static str,
    log: Arc<Mutex<Vec<String>>>,
}

impl Drop for DropGuard {
    fn drop(&mut self) {
        self.log.lock().unwrap().push(format!("drop:{}", self.label));
    }
}

/// 用 `rayon::scope` 原地修改互不相交的可变切片（直接借用栈上切片，无需 `Arc`/`Mutex`/`'static`）。
pub fn mutate_disjoint_rayon_scope(pool: &ThreadPool, data: &mut [i64], chunk_size: usize) {
    pool.install(|| {
        rayon::scope(|s| {
            for (chunk_idx, chunk) in data.chunks_mut(chunk_size).enumerate() {
                s.spawn(move |_| {
                    let offset = (chunk_idx * chunk_size) as i64;
                    for (i, slot) in chunk.iter_mut().enumerate() {
                        *slot = *slot * 2 + offset + i as i64;
                    }
                });
            }
        });
    });
}

/// 对照标准库 `std::thread::scope`：同样的借用边界，但每个 chunk 直接创建 OS 线程而非复用工作窃取池。
pub fn mutate_disjoint_std_scope(data: &mut [i64], chunk_size: usize) {
    thread::scope(|s| {
        for (chunk_idx, chunk) in data.chunks_mut(chunk_size).enumerate() {
            s.spawn(move || {
                let offset = (chunk_idx * chunk_size) as i64;
                for (i, slot) in chunk.iter_mut().enumerate() {
                    *slot = *slot * 2 + offset + i as i64;
                }
            });
        }
    });
}

/// 用 `split_at_mut` + `rayon::join` 递归二分处理互不相交切片。
pub fn mutate_disjoint_join(pool: &ThreadPool, data: &mut [i64], threshold: usize) {
    fn rec(slice: &mut [i64], base: usize, threshold: usize) {
        if slice.len() <= threshold {
            for (i, slot) in slice.iter_mut().enumerate() {
                *slot = *slot * 2 + (base + i) as i64;
            }
            return;
        }
        let mid = slice.len() / 2;
        let (left, right) = slice.split_at_mut(mid);
        rayon::join(
            || rec(left, base, threshold),
            || rec(right, base + mid, threshold),
        );
    }

    pool.install(|| rec(data, 0, threshold.max(1)));
}

#[derive(Debug, Clone)]
pub struct PanicPropagationReport {
    pub join_panicked: bool,
    pub join_drops: Vec<String>,
    pub join_pool_recovered_sum: i64,
    pub scope_panicked: bool,
    pub scope_siblings_completed: usize,
    pub scope_drops: Vec<String>,
    pub scope_pool_recovered_sum: i64,
}

/// 验证 `rayon::join` 和 `rayon::scope` 的 panic 传播、`DropGuard` 清理以及线程池恢复可用性。
pub fn run_panic_propagation_experiment(pool: &ThreadPool) -> PanicPropagationReport {
    // 1. rayon::join 右分支 panic
    let join_log = Arc::new(Mutex::new(Vec::new()));
    let join_log_l = Arc::clone(&join_log);
    let join_log_r = Arc::clone(&join_log);
    let join_res = catch_unwind(AssertUnwindSafe(|| {
        pool.install(|| {
            rayon::join(
                || {
                    let _g = DropGuard {
                        label: "join-left",
                        log: join_log_l,
                    };
                    (0..1000).sum::<i64>()
                },
                || -> i64 {
                    let _g = DropGuard {
                        label: "join-right",
                        log: join_log_r,
                    };
                    panic!("join right boom");
                },
            )
        })
    }));
    let join_pool_recovered_sum = pool.install(|| rayon::join(|| 20i64, || 22i64)).0 + 22;

    // 2. rayon::scope 1 个任务 panic + 3 个兄弟任务继续完成
    let scope_log = Arc::new(Mutex::new(Vec::new()));
    let siblings = Arc::new(AtomicUsize::new(0));
    let scope_res = catch_unwind(AssertUnwindSafe(|| {
        pool.install(|| {
            rayon::scope(|s| {
                for id in 0..3 {
                    let log = Arc::clone(&scope_log);
                    let sib = Arc::clone(&siblings);
                    let label = match id {
                        0 => "sib-0",
                        1 => "sib-1",
                        _ => "sib-2",
                    };
                    s.spawn(move |_| {
                        let _g = DropGuard { label, log };
                        sib.fetch_add(1, Ordering::AcqRel);
                    });
                }
                let bad_log = Arc::clone(&scope_log);
                s.spawn(move |_| {
                    let _g = DropGuard {
                        label: "panic-task",
                        log: bad_log,
                    };
                    panic!("scope boom");
                });
            });
        });
    }));
    let scope_pool_recovered_sum = pool.install(|| {
        let (a, b) = rayon::join(|| 10i64, || 32i64);
        a + b
    });

    let mut join_drops = join_log.lock().unwrap().clone();
    join_drops.sort();
    let mut scope_drops = scope_log.lock().unwrap().clone();
    scope_drops.sort();

    PanicPropagationReport {
        join_panicked: join_res.is_err(),
        join_drops,
        join_pool_recovered_sum,
        scope_panicked: scope_res.is_err(),
        scope_siblings_completed: siblings.load(Ordering::Acquire),
        scope_drops,
        scope_pool_recovered_sum,
    }
}
