use crate::traced_range::{SplitEvent, TracedRange};
use rayon::ThreadPoolBuilder;
use rayon::iter::plumbing::{UnindexedConsumer, UnindexedProducer, bridge_unindexed};
use rayon::prelude::*;
use std::ops::Range;
use std::sync::{Arc, Mutex};

/// 非索引并行源：模拟链表/分块文件等无法在 O(1) 内按偏移随机拆分的输入。
/// 只能实现 `ParallelIterator` + `UnindexedProducer`（走 `bridge_unindexed`），
/// 因此不支持 `zip` / `enumerate` / `rev` 等需要 `IndexedParallelIterator` 的算子。
pub struct TracedUnindexed {
    chunks: Vec<Range<usize>>,
    log: Arc<Mutex<Vec<SplitEvent>>>,
}

impl TracedUnindexed {
    pub fn new(chunks: Vec<Range<usize>>, log: Arc<Mutex<Vec<SplitEvent>>>) -> Self {
        Self { chunks, log }
    }
}

struct ChunkUnindexedProducer {
    chunks: Vec<Range<usize>>,
    log: Arc<Mutex<Vec<SplitEvent>>>,
}

impl UnindexedProducer for ChunkUnindexedProducer {
    type Item = usize;

    fn split(mut self) -> (Self, Option<Self>) {
        if self.chunks.len() > 1 {
            let mid_chunk = self.chunks.len() / 2;
            let right_chunks = self.chunks.split_off(mid_chunk);
            let start = self.chunks.first().map(|r| r.start).unwrap_or(0);
            let mid = right_chunks.first().map(|r| r.start).unwrap_or(start);
            let end = right_chunks.last().map(|r| r.end).unwrap_or(mid);
            self.log.lock().unwrap().push(SplitEvent {
                kind: "unindexed_split",
                start,
                mid,
                end,
                thread_index: rayon::current_thread_index(),
            });
            let right = ChunkUnindexedProducer {
                chunks: right_chunks,
                log: Arc::clone(&self.log),
            };
            (self, Some(right))
        } else if let Some(only) = self.chunks.pop() {
            let len = only.end - only.start;
            if len > 1 {
                let mid = only.start + len / 2;
                self.log.lock().unwrap().push(SplitEvent {
                    kind: "unindexed_split",
                    start: only.start,
                    mid,
                    end: only.end,
                    thread_index: rayon::current_thread_index(),
                });
                let left = ChunkUnindexedProducer {
                    chunks: vec![only.start..mid],
                    log: Arc::clone(&self.log),
                };
                let right = ChunkUnindexedProducer {
                    chunks: vec![mid..only.end],
                    log: Arc::clone(&self.log),
                };
                (left, Some(right))
            } else {
                self.chunks.push(only);
                (self, None)
            }
        } else {
            (self, None)
        }
    }

    fn fold_with<F>(self, folder: F) -> F
    where
        F: rayon::iter::plumbing::Folder<Self::Item>,
    {
        let flat = self.chunks.into_iter().flatten();
        folder.consume_iter(flat)
    }
}

impl ParallelIterator for TracedUnindexed {
    type Item = usize;

    fn drive_unindexed<C>(self, consumer: C) -> C::Result
    where
        C: UnindexedConsumer<Self::Item>,
    {
        bridge_unindexed(
            ChunkUnindexedProducer {
                chunks: self.chunks,
                log: self.log,
            },
            consumer,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThresholdRow {
    pub min_len: usize,
    pub splits: usize,
    pub sum: usize,
    pub sample_events: Vec<SplitEvent>,
}

/// 在 4 线程池上扫描不同 `min_len` 阈值，观察拆分次数的变化。
pub fn run_threshold_sweep(len: usize, thresholds: &[usize]) -> Vec<ThresholdRow> {
    let pool = ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .expect("build 4-thread pool");

    thresholds
        .iter()
        .map(|&min_len| {
            let log = Arc::new(Mutex::new(Vec::new()));
            let log_c = Arc::clone(&log);
            let sum = pool.install(|| TracedRange::new(0, len, min_len, log_c).sum());
            let events = log.lock().unwrap().clone();
            let sample_events = events.iter().take(4).cloned().collect();
            ThresholdRow {
                min_len,
                splits: events.len(),
                sum,
                sample_events,
            }
        })
        .collect()
}
