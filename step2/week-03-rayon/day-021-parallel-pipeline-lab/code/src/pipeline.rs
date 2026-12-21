use rayon::ThreadPool;
use std::collections::HashSet;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineError {
    InvalidThreshold,
    EmptyInput,
    TaskPanicked(String),
}

impl fmt::Display for PipelineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidThreshold => f.write_str("threshold must be greater than 0"),
            Self::EmptyInput => f.write_str("input slice must not be empty"),
            Self::TaskPanicked(msg) => write!(f, "pipeline task panicked: {msg}"),
        }
    }
}

impl std::error::Error for PipelineError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineStats {
    pub total_items: usize,
    pub leaf_tasks: usize,
    pub splits: usize,
    pub stolen_tasks: usize,
    pub distinct_workers: usize,
}

struct AtomicTracker {
    leaf_tasks: AtomicUsize,
    splits: AtomicUsize,
    stolen_tasks: AtomicUsize,
    workers: Mutex<HashSet<usize>>,
}

impl AtomicTracker {
    fn new() -> Self {
        Self {
            leaf_tasks: AtomicUsize::new(0),
            splits: AtomicUsize::new(0),
            stolen_tasks: AtomicUsize::new(0),
            workers: Mutex::new(HashSet::new()),
        }
    }

    fn record_worker(&self, idx: usize) {
        self.workers.lock().unwrap().insert(idx);
    }

    fn into_stats(self, total_items: usize) -> PipelineStats {
        let distinct_workers = self.workers.lock().unwrap().len();
        PipelineStats {
            total_items,
            leaf_tasks: self.leaf_tasks.load(Ordering::Acquire),
            splits: self.splits.load(Ordering::Acquire),
            stolen_tasks: self.stolen_tasks.load(Ordering::Acquire),
            distinct_workers,
        }
    }
}

fn panic_payload_to_string(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic".to_string()
    }
}

/// 确定性并行 map/reduce：
/// - 始终在 `mid = slice.len() / 2` 处递归二分，直到 `len <= threshold`
/// - 始终按严格的 `(left, right)` 顺序 combine，因此即使归约操作非交换，结果也在 1/2/4 线程间严格一致
/// - 记录 `splits` / `leaf_tasks` / `stolen_tasks` / `distinct_workers`
/// - 用 `catch_unwind` 把任务 panic 转为可处理的 `Err(PipelineError::TaskPanicked)`，线程池可继续复用
pub fn deterministic_map_reduce<T, R, M, C>(
    pool: &ThreadPool,
    data: &[T],
    threshold: usize,
    map_fn: &M,
    combine_fn: &C,
) -> Result<(R, PipelineStats), PipelineError>
where
    T: Sync,
    R: Send,
    M: Fn(&[T]) -> R + Sync,
    C: Fn(R, R) -> R + Sync,
{
    if threshold == 0 {
        return Err(PipelineError::InvalidThreshold);
    }
    if data.is_empty() {
        return Err(PipelineError::EmptyInput);
    }

    fn run<T, R, M, C>(
        slice: &[T],
        threshold: usize,
        parent_worker: Option<usize>,
        tracker: &AtomicTracker,
        map_fn: &M,
        combine_fn: &C,
    ) -> R
    where
        T: Sync,
        R: Send,
        M: Fn(&[T]) -> R + Sync,
        C: Fn(R, R) -> R + Sync,
    {
        let cur_worker = rayon::current_thread_index();
        if let Some(w) = cur_worker {
            tracker.record_worker(w);
            if let Some(p) = parent_worker
                && w != p
            {
                tracker.stolen_tasks.fetch_add(1, Ordering::Relaxed);
            }
        }

        if slice.len() <= threshold {
            tracker.leaf_tasks.fetch_add(1, Ordering::Relaxed);
            return map_fn(slice);
        }

        tracker.splits.fetch_add(1, Ordering::Relaxed);
        let mid = slice.len() / 2;
        let (left, right) = slice.split_at(mid);
        let (l_val, r_val) = rayon::join(
            || run(left, threshold, cur_worker, tracker, map_fn, combine_fn),
            || run(right, threshold, cur_worker, tracker, map_fn, combine_fn),
        );
        combine_fn(l_val, r_val)
    }

    let tracker = AtomicTracker::new();
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        pool.install(|| run(data, threshold, None, &tracker, map_fn, combine_fn))
    }));

    match outcome {
        Ok(val) => Ok((val, tracker.into_stats(data.len()))),
        Err(payload) => Err(PipelineError::TaskPanicked(panic_payload_to_string(payload))),
    }
}
