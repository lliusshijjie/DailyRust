use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, ThreadId};
use std::time::Duration;
use tokio::runtime::{Builder, Runtime};

#[derive(Debug, Clone)]
pub struct TaskRecord {
    pub task_id: usize,
    pub source: &'static str,
    pub kind: &'static str,
    pub thread_name: String,
    pub thread_id: ThreadId,
    pub finished_before_long: bool,
}

#[derive(Debug)]
pub struct WorkStealReport {
    pub owner_thread: String,
    pub stolen_count: usize,
    pub stolen_before_long: usize,
    pub distinct_workers: usize,
    pub records: Vec<TaskRecord>,
}

#[derive(Debug)]
pub struct InjectionReport {
    pub total_tasks: usize,
    pub per_worker: BTreeMap<String, usize>,
}

fn build_two_worker_rt(prefix: &'static str) -> Runtime {
    let next_id = AtomicUsize::new(0);
    Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name_fn(move || {
            let id = next_id.fetch_add(1, Ordering::Relaxed);
            format!("{prefix}-w{id}")
        })
        .enable_time()
        .build()
        .expect("build 2-worker runtime")
}

/// 确定性工作窃取实验：
/// - 在 worker A 上先 `tokio::spawn` 8 个短任务（进入 A 的 LIFO 槽和本地队列）
/// - 紧接着 A 执行“长任务”，用 `Condvar` 等待另一个 worker 窃取并完成至少 1 个短任务
/// - 因此无需脆性 sleep 就能观察到本地队列 -> 工作窃取 -> 提前完成
pub fn run_work_stealing_experiment() -> WorkStealReport {
    let rt = build_two_worker_rt("steal");
    let records = Arc::new(Mutex::new(Vec::new()));
    let steal_signal = Arc::new((Mutex::new(0usize), Condvar::new()));
    let long_done = Arc::new(AtomicBool::new(false));
    let owner_name = Arc::new(Mutex::new(String::new()));

    let records_c = Arc::clone(&records);
    let steal_signal_c = Arc::clone(&steal_signal);
    let long_done_c = Arc::clone(&long_done);
    let owner_name_c = Arc::clone(&owner_name);

    rt.block_on(async move {
        let coord = tokio::spawn(async move {
            let owner_tid = thread::current().id();
            let owner_tname = thread::current().name().unwrap_or("unknown").to_string();
            *owner_name_c.lock().unwrap() = owner_tname;

            let mut handles = Vec::with_capacity(8);
            for task_id in 0..8 {
                let rec = Arc::clone(&records_c);
                let sig = Arc::clone(&steal_signal_c);
                let done = Arc::clone(&long_done_c);
                handles.push(tokio::spawn(async move {
                    let tid = thread::current().id();
                    let tname = thread::current().name().unwrap_or("unknown").to_string();
                    let before_long = !done.load(Ordering::Acquire);
                    rec.lock().unwrap().push(TaskRecord {
                        task_id,
                        source: "local_queue",
                        kind: "short",
                        thread_name: tname,
                        thread_id: tid,
                        finished_before_long: before_long,
                    });
                    if tid != owner_tid {
                        let (lock, cv) = &*sig;
                        let mut count = lock.lock().unwrap();
                        *count += 1;
                        cv.notify_all();
                    }
                }));
            }

            // 模拟占住 worker A 的长任务：直到 worker B 至少窃取并执行 1 个任务才放行。
            {
                let (lock, cv) = &*steal_signal_c;
                let guard = lock.lock().unwrap();
                let (_guard, _) = cv
                    .wait_timeout_while(guard, Duration::from_secs(2), |stolen| *stolen == 0)
                    .expect("condvar wait");
            }
            long_done_c.store(true, Ordering::Release);

            records_c.lock().unwrap().push(TaskRecord {
                task_id: 99,
                source: "owner",
                kind: "long",
                thread_name: thread::current().name().unwrap_or("unknown").to_string(),
                thread_id: owner_tid,
                finished_before_long: false,
            });

            for h in handles {
                h.await.expect("short task");
            }
            owner_tid
        });

        let owner_tid = coord.await.expect("coordinator task");
        let snapshot = records.lock().unwrap().clone();
        let owner_thread = owner_name.lock().unwrap().clone();

        let stolen_count = snapshot
            .iter()
            .filter(|r| r.kind == "short" && r.thread_id != owner_tid)
            .count();
        let stolen_before_long = snapshot
            .iter()
            .filter(|r| r.kind == "short" && r.thread_id != owner_tid && r.finished_before_long)
            .count();
        let distinct_workers = snapshot
            .iter()
            .map(|r| r.thread_id)
            .collect::<HashSet<_>>()
            .len();

        WorkStealReport {
            owner_thread,
            stolen_count,
            stolen_before_long,
            distinct_workers,
            records: snapshot,
        }
    })
}

/// 全局注入队列实验：从运行时外部 `rt.spawn(...)` 投递 16 个任务。
/// 所有任务先进入全局 injection queue，再由两个 worker 线程协作拉取执行。
pub fn run_injection_queue_experiment() -> InjectionReport {
    let rt = build_two_worker_rt("inj");
    let per_worker = Arc::new(Mutex::new(BTreeMap::<String, usize>::new()));
    let total_tasks = 16;

    let mut handles = Vec::with_capacity(total_tasks);
    for _ in 0..total_tasks {
        let map = Arc::clone(&per_worker);
        handles.push(rt.spawn(async move {
            tokio::task::yield_now().await;
            let name = thread::current().name().unwrap_or("unknown").to_string();
            *map.lock().unwrap().entry(name).or_insert(0) += 1;
        }));
    }

    rt.block_on(async move {
        for h in handles {
            h.await.expect("injected task");
        }
    });

    let snapshot = per_worker.lock().unwrap().clone();
    InjectionReport {
        total_tasks,
        per_worker: snapshot,
    }
}
