use crate::pipeline::{PipelineStats, deterministic_map_reduce};
use rayon::ThreadPoolBuilder;
use std::time::Instant;

const HASH_BASE: u64 = 131;

/// 结合律但非交换律的有序摘要（多项式滚动哈希 mod 2^64）：
/// 任意交换左右子区间都会改变 hash，而按顺序合并则与切分树和线程数完全无关。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrderedDigest {
    pub hash: u64,
    pub count: u64,
}

impl OrderedDigest {
    pub fn from_chunk(chunk: &[u64], rounds: u32) -> Self {
        let mut hash = 0u64;
        for &v in chunk {
            let mixed = mix_u64(v, rounds);
            hash = hash.wrapping_mul(HASH_BASE).wrapping_add(mixed);
        }
        Self {
            hash,
            count: chunk.len() as u64,
        }
    }

    pub fn combine(left: Self, right: Self) -> Self {
        let factor = HASH_BASE.wrapping_pow(right.count as u32);
        Self {
            hash: left.hash.wrapping_mul(factor).wrapping_add(right.hash),
            count: left.count + right.count,
        }
    }
}

#[inline]
pub fn mix_u64(mut x: u64, rounds: u32) -> u64 {
    for _ in 0..rounds {
        x = x.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(17);
        x ^= x >> 29;
    }
    x
}

#[derive(Debug, Clone)]
pub struct BenchmarkRow {
    pub threads: usize,
    pub threshold: usize,
    pub elapsed_us: u128,
    pub speedup_vs_1t: f64,
    pub digest: OrderedDigest,
    pub stats: PipelineStats,
}

pub fn run_speedup_matrix() -> Vec<BenchmarkRow> {
    let data: Vec<u64> = (0..32_768u64).collect();
    let rounds = 32;
    let thresholds = [128usize, 1024, 8192];
    let thread_counts = [1usize, 2, 4];
    let mut rows = Vec::new();

    for &threshold in &thresholds {
        let mut baseline_us = 1u128;
        for &threads in &thread_counts {
            let pool = ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .expect("build pool");
            let t0 = Instant::now();
            let (digest, stats) = deterministic_map_reduce(
                &pool,
                &data,
                threshold,
                &|chunk| OrderedDigest::from_chunk(chunk, rounds),
                &OrderedDigest::combine,
            )
            .expect("pipeline must succeed");
            let elapsed_us = t0.elapsed().as_micros().max(1);
            if threads == 1 {
                baseline_us = elapsed_us;
            }
            rows.push(BenchmarkRow {
                threads,
                threshold,
                elapsed_us,
                speedup_vs_1t: baseline_us as f64 / elapsed_us as f64,
                digest,
                stats,
            });
        }
    }

    rows
}
