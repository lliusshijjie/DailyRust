use rayon::ThreadPoolBuilder;
use rayon::prelude::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct StealRecord {
    pub task_id: usize,
    pub worker_idx: usize,
    pub stolen: bool,
    pub before_long_done: bool,
}

#[derive(Debug, Clone)]
pub struct StealReport {
    pub num_threads: usize,
    pub owner_idx: usize,
    pub stolen_count: usize,
    pub stolen_before_long: usize,
    pub distinct_workers: usize,
    pub records: Vec<StealRecord>,
}

#[derive(Debug, Clone)]
pub struct WakeupReport {
    pub num_threads: usize,
    pub started_workers: usize,
    pub wave1_sum: u64,
    pub woken_workers: Vec<usize>,
}

/// 确定性工作窃取实验：
/// - 在 owner worker 的 `rayon::scope` 中投递 16 个短任务（进入 owner 本地 deque）
/// - owner 紧接着执行“长任务”，用 `Condvar` 等待至少 1 个短任务被其他空闲 worker 窃取并执行
/// - 因此无需脆性 sleep 就能稳定观察到工作窃取与提前完成
pub fn run_work_stealing_experiment(num_threads: usize) -> StealReport {
    assert!(num_threads >= 2, "need at least 2 workers to observe stealing");
    let pool = ThreadPoolBuilder::new()
        .num_threads(num_threads)
        .build()
        .expect("build thread pool");

    let records = Arc::new(Mutex::new(Vec::new()));
    let steal_sig = Arc::new((Mutex::new(0usize), Condvar::new()));
    let long_done = Arc::new(AtomicBool::new(false));

    let owner_idx = pool.install(|| {
        let owner = rayon::current_thread_index().expect("running on rayon worker");
        let rec_outer = Arc::clone(&records);
        let sig_outer = Arc::clone(&steal_sig);
        let done_outer = Arc::clone(&long_done);

        rayon::scope(|s| {
            for task_id in 0..16 {
                let rec = Arc::clone(&rec_outer);
                let sig = Arc::clone(&sig_outer);
                let done = Arc::clone(&done_outer);
                s.spawn(move |_| {
                    let worker_idx = rayon::current_thread_index().expect("worker index");
                    let stolen = worker_idx != owner;
                    let before_long_done = !done.load(Ordering::Acquire);
                    rec.lock().unwrap().push(StealRecord {
                        task_id,
                        worker_idx,
                        stolen,
                        before_long_done,
                    });
                    if stolen {
                        let (lock, cv) = &*sig;
                        let mut count = lock.lock().unwrap();
                        *count += 1;
                        cv.notify_all();
                    }
                });
            }

            // 模拟 owner 线程被长任务占住，直到其他 worker 窃取并完成至少 1 个短任务。
            let (lock, cv) = &*sig_outer;
            let guard = lock.lock().unwrap();
            let (_guard, _) = cv
                .wait_timeout_while(guard, Duration::from_secs(2), |c| *c == 0)
                .expect("wait for steal");
            done_outer.store(true, Ordering::Release);
        });

        owner
    });

    let snapshot = records.lock().unwrap().clone();
    let stolen_count = snapshot.iter().filter(|r| r.stolen).count();
    let stolen_before_long = snapshot
        .iter()
        .filter(|r| r.stolen && r.before_long_done)
        .count();
    let distinct_workers = snapshot
        .iter()
        .map(|r| r.worker_idx)
        .collect::<HashSet<_>>()
        .len();

    StealReport {
        num_threads,
        owner_idx,
        stolen_count,
        stolen_before_long,
        distinct_workers,
        records: snapshot,
    }
}

/// 睡眠与唤醒实验：
/// - 第 1 波并行计算启动所有 worker（由 `start_handler` 计数）
/// - 静默 25ms 让空闲 worker 经由 spin/yield 进入 sleep
/// - 第 2 波 `pool.broadcast` 唤醒全部 worker，确认无一丢失
pub fn run_sleep_wakeup_experiment(num_threads: usize) -> WakeupReport {
    let started = Arc::new(AtomicUsize::new(0));
    let started_c = Arc::clone(&started);
    let pool = ThreadPoolBuilder::new()
        .num_threads(num_threads)
        .start_handler(move |_| {
            started_c.fetch_add(1, Ordering::Relaxed);
        })
        .build()
        .expect("build thread pool");

    let wave1_sum: u64 = pool.install(|| (0u64..10_000).into_par_iter().sum());
    thread::sleep(Duration::from_millis(25));

    let mut woken_workers = pool.broadcast(|ctx| ctx.index());
    woken_workers.sort_unstable();

    WakeupReport {
        num_threads,
        started_workers: started.load(Ordering::Acquire),
        wave1_sum,
        woken_workers,
    }
}
