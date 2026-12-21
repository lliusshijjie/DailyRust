use rayon::iter::plumbing::{Consumer, Producer, ProducerCallback, UnindexedConsumer, bridge};
use rayon::prelude::*;
use std::sync::{Arc, Mutex};

/// 记录一次拆分动作，用于对照 `IndexedParallelIterator` 与 `UnindexedProducer` 的行为。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitEvent {
    pub kind: &'static str,
    pub start: usize,
    pub mid: usize,
    pub end: usize,
    pub thread_index: Option<usize>,
}

/// 可观测的索引并行区间：在 `Producer::split_at` 中记录拆分边界与执行线程。
pub struct TracedRange {
    start: usize,
    end: usize,
    min_len: usize,
    log: Arc<Mutex<Vec<SplitEvent>>>,
}

impl TracedRange {
    pub fn new(start: usize, end: usize, min_len: usize, log: Arc<Mutex<Vec<SplitEvent>>>) -> Self {
        assert!(start <= end, "start must be <= end");
        Self {
            start,
            end,
            min_len: min_len.max(1),
            log,
        }
    }
}

struct TracedProducer {
    start: usize,
    end: usize,
    min_len: usize,
    log: Arc<Mutex<Vec<SplitEvent>>>,
}

impl Producer for TracedProducer {
    type Item = usize;
    type IntoIter = std::ops::Range<usize>;

    fn into_iter(self) -> Self::IntoIter {
        self.start..self.end
    }

    fn min_len(&self) -> usize {
        self.min_len
    }

    fn split_at(self, index: usize) -> (Self, Self) {
        let mid = self.start + index;
        self.log.lock().unwrap().push(SplitEvent {
            kind: "indexed_split_at",
            start: self.start,
            mid,
            end: self.end,
            thread_index: rayon::current_thread_index(),
        });
        let left = TracedProducer {
            start: self.start,
            end: mid,
            min_len: self.min_len,
            log: Arc::clone(&self.log),
        };
        let right = TracedProducer {
            start: mid,
            end: self.end,
            min_len: self.min_len,
            log: self.log,
        };
        (left, right)
    }
}

impl ParallelIterator for TracedRange {
    type Item = usize;

    fn drive_unindexed<C>(self, consumer: C) -> C::Result
    where
        C: UnindexedConsumer<Self::Item>,
    {
        bridge(self, consumer)
    }

    fn opt_len(&self) -> Option<usize> {
        Some(self.len())
    }
}

impl IndexedParallelIterator for TracedRange {
    fn len(&self) -> usize {
        self.end - self.start
    }

    fn drive<C>(self, consumer: C) -> C::Result
    where
        C: Consumer<Self::Item>,
    {
        bridge(self, consumer)
    }

    fn with_producer<CB>(self, callback: CB) -> CB::Output
    where
        CB: ProducerCallback<Self::Item>,
    {
        callback.callback(TracedProducer {
            start: self.start,
            end: self.end,
            min_len: self.min_len,
            log: self.log,
        })
    }
}
