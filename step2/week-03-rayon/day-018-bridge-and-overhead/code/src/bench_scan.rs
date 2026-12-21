use rayon::ThreadPoolBuilder;
use rayon::prelude::*;
use std::time::Instant;

/// 确定性 CPU 混淆函数，用来控制每个元素的计算权重并定位串行/并行收益交叉点。
#[inline]
pub fn mix_u64(mut x: u64, rounds: u32) -> u64 {
    for _ in 0..rounds {
        x = x.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(17);
        x ^= x >> 29;
    }
    x
}

#[derive(Debug, Clone)]
pub struct ScanRow {
    pub size: usize,
    pub threads: usize,
    pub serial_us: u128,
    pub parallel_us: u128,
    pub speedup: f64,
    pub checksum_match: bool,
}

/// 扫描不同数据规模与线程数，输出串行与并行的耗时及加速比（并校验结果完全一致）。
pub fn run_size_thread_scan(sizes: &[usize], threads: &[usize], rounds: u32) -> Vec<ScanRow> {
    let mut rows = Vec::new();
    for &size in sizes {
        let data: Vec<u64> = (0..size as u64).collect();
        let t0 = Instant::now();
        let serial_sum: u64 = data
            .iter()
            .copied()
            .map(|x| mix_u64(x, rounds))
            .fold(0u64, u64::wrapping_add);
        let serial_us = t0.elapsed().as_micros().max(1);

        for &n_threads in threads {
            let pool = ThreadPoolBuilder::new()
                .num_threads(n_threads)
                .build()
                .expect("build pool");
            let tp = Instant::now();
            let par_sum: u64 = pool.install(|| {
                data.par_iter()
                    .copied()
                    .map(|x| mix_u64(x, rounds))
                    .reduce(|| 0u64, u64::wrapping_add)
            });
            let parallel_us = tp.elapsed().as_micros().max(1);

            rows.push(ScanRow {
                size,
                threads: n_threads,
                serial_us,
                parallel_us,
                speedup: serial_us as f64 / parallel_us as f64,
                checksum_match: serial_sum == par_sum,
            });
        }
    }
    rows
}
