use rayon::ThreadPoolBuilder;
use rayon::prelude::*;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NestedReport {
    pub nested_sum: u64,
    pub flat_sum: u64,
    pub matched: bool,
}

#[derive(Debug, Clone)]
pub struct ContentionReport {
    pub expected_sum: u64,
    pub mutex_sum: u64,
    pub atomic_sum: u64,
    pub fold_sum: u64,
    pub mutex_ops: usize,
    pub atomic_ops: usize,
    pub fold_merges: usize,
    pub mutex_us: u128,
    pub atomic_us: u128,
    pub fold_us: u128,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GranularityReport {
    pub expected_sum: u64,
    pub fine_sum: u64,
    pub coarse_sum: u64,
    pub fine_chunks: usize,
    pub coarse_chunks: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsolationReport {
    pub busy_pool_saturated_workers: usize,
    pub urgent_done_while_busy: usize,
    pub global_pool_sanity_sum: u64,
}

/// 1. 嵌套并行：在 2 线程池里执行 16×16 的外层 `par_iter` × 内层 `par_iter`。
///    Rayon 借助工作窃取而非阻塞等待子任务，不会像固定线程池提交那样死锁。
pub fn run_nested_parallel_experiment() -> NestedReport {
    let pool = ThreadPoolBuilder::new().num_threads(2).build().unwrap();
    let matrix: Vec<Vec<u64>> = (0..16u64)
        .map(|r| (0..16u64).map(|c| r * 16 + c).collect())
        .collect();

    let nested_sum: u64 = pool.install(|| {
        matrix
            .par_iter()
            .map(|row| row.par_iter().copied().sum::<u64>())
            .sum()
    });
    let flat_sum: u64 = pool.install(|| matrix.par_iter().flat_map(|r| r.par_iter()).copied().sum());

    NestedReport {
        nested_sum,
        flat_sum,
        matched: nested_sum == flat_sum,
    }
}

/// 2. 共享写争用对比：`Mutex<u64>` vs `AtomicU64` vs 无锁 `fold + reduce`。
pub fn run_shared_write_vs_fold_experiment(n: usize) -> ContentionReport {
    let pool = ThreadPoolBuilder::new().num_threads(4).build().unwrap();
    let expected_sum: u64 = (0..n as u64).sum();

    let tm = Instant::now();
    let m = Mutex::new(0u64);
    let m_ops = AtomicUsize::new(0);
    pool.install(|| {
        (0..n as u64).into_par_iter().for_each(|v| {
            *m.lock().unwrap() += v;
            m_ops.fetch_add(1, Ordering::Relaxed);
        });
    });
    let mutex_us = tm.elapsed().as_micros();
    let mutex_sum = *m.lock().unwrap();

    let ta = Instant::now();
    let a = AtomicU64::new(0);
    let a_ops = AtomicUsize::new(0);
    pool.install(|| {
        (0..n as u64).into_par_iter().for_each(|v| {
            a.fetch_add(v, Ordering::Relaxed);
            a_ops.fetch_add(1, Ordering::Relaxed);
        });
    });
    let atomic_us = ta.elapsed().as_micros();
    let atomic_sum = a.load(Ordering::Relaxed);

    let tf = Instant::now();
    let merges = AtomicUsize::new(0);
    let fold_sum = pool.install(|| {
        (0..n as u64)
            .into_par_iter()
            .fold(|| 0u64, |acc, v| acc + v)
            .reduce(
                || 0u64,
                |l, r| {
                    merges.fetch_add(1, Ordering::Relaxed);
                    l + r
                },
            )
    });
    let fold_us = tf.elapsed().as_micros();

    ContentionReport {
        expected_sum,
        mutex_sum,
        atomic_sum,
        fold_sum,
        mutex_ops: m_ops.load(Ordering::Relaxed),
        atomic_ops: a_ops.load(Ordering::Relaxed),
        fold_merges: merges.load(Ordering::Relaxed),
        mutex_us,
        atomic_us,
        fold_us,
    }
}

/// 3. 过度切分 vs 合理粒度：统计 `fold` 初始化闭包被调用的次数（近似任务分块数）。
pub fn run_oversplitting_experiment(n: usize) -> GranularityReport {
    let pool = ThreadPoolBuilder::new().num_threads(4).build().unwrap();
    let expected_sum: u64 = (0..n as u64).sum();

    let fine_chunks = AtomicUsize::new(0);
    let fine_sum = pool.install(|| {
        (0..n)
            .into_par_iter()
            .with_max_len(1)
            .fold(
                || {
                    fine_chunks.fetch_add(1, Ordering::Relaxed);
                    0u64
                },
                |acc, v| acc + v as u64,
            )
            .sum()
    });

    let coarse_chunks = AtomicUsize::new(0);
    let coarse_sum = pool.install(|| {
        (0..n)
            .into_par_iter()
            .with_min_len(1024)
            .fold(
                || {
                    coarse_chunks.fetch_add(1, Ordering::Relaxed);
                    0u64
                },
                |acc, v| acc + v as u64,
            )
            .sum()
    });

    GranularityReport {
        expected_sum,
        fine_sum,
        coarse_sum,
        fine_chunks: fine_chunks.load(Ordering::Relaxed),
        coarse_chunks: coarse_chunks.load(Ordering::Relaxed),
    }
}

/// 4. 自定义池隔离：把 `busy_pool` 的全部 2 个线程占满后，
///    独立的 `urgent_pool` 仍能立刻完成 8 个紧急任务，不受争用影响。
pub fn run_pool_isolation_experiment() -> IsolationReport {
    let busy_pool = ThreadPoolBuilder::new().num_threads(2).build().unwrap();
    let urgent_pool = ThreadPoolBuilder::new().num_threads(2).build().unwrap();

    let entered = Arc::new((Mutex::new(0usize), Condvar::new()));
    let release = Arc::new((Mutex::new(false), Condvar::new()));

    for _ in 0..2 {
        let entered_c = Arc::clone(&entered);
        let release_c = Arc::clone(&release);
        busy_pool.spawn(move || {
            {
                let (lock, cv) = &*entered_c;
                let mut c = lock.lock().unwrap();
                *c += 1;
                cv.notify_all();
            }
            let (lock, cv) = &*release_c;
            let guard = lock.lock().unwrap();
            let (_g, _) = cv
                .wait_timeout_while(guard, Duration::from_secs(2), |r| !*r)
                .expect("wait release");
        });
    }

    let saturated = {
        let (lock, cv) = &*entered;
        let guard = lock.lock().unwrap();
        let (guard, _) = cv
            .wait_timeout_while(guard, Duration::from_secs(2), |c| *c < 2)
            .expect("wait busy saturation");
        *guard
    };

    let urgent_done_while_busy = urgent_pool.install(|| {
        (0..8usize)
            .into_par_iter()
            .map(|_| 1usize)
            .sum::<usize>()
    });

    {
        let (lock, cv) = &*release;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
    drop(busy_pool);

    let global_pool_sanity_sum: u64 = (0u64..100).into_par_iter().sum();

    IsolationReport {
        busy_pool_saturated_workers: saturated,
        urgent_done_while_busy,
        global_pool_sanity_sum,
    }
}
