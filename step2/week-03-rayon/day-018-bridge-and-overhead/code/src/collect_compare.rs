use rayon::ThreadPoolBuilder;
use rayon::prelude::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectReport {
    pub indexed_len: usize,
    pub filtered_len: usize,
    pub reused_len: usize,
    pub order_preserved: bool,
    pub reused_same_buffer: bool,
}

/// 对比三种 Rayon `collect` 路径：
/// 1. 索引 `map().collect::<Vec<_>>()`：预先分配精确容量，各线程直接写互不相交的切片。
/// 2. 非索引 `filter().collect::<Vec<_>>()`：先收集成链表块再按原顺序合并（仍保序，但有额外分配）。
/// 3. `collect_into_vec(&mut buf)`：复用调用方已预留容量的缓冲区，避免重新分配堆内存。
pub fn run_collect_comparison(n: usize) -> CollectReport {
    let pool = ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .expect("build pool");
    let input: Vec<u64> = (0..n as u64).collect();

    let expected_indexed: Vec<u64> = input.iter().map(|&x| x * 3 + 1).collect();
    let expected_filtered: Vec<u64> = input.iter().copied().filter(|&x| x % 3 == 0).collect();

    let indexed: Vec<u64> = pool.install(|| input.par_iter().map(|&x| x * 3 + 1).collect());
    let filtered: Vec<u64> = pool.install(|| {
        input
            .par_iter()
            .copied()
            .filter(|&x| x % 3 == 0)
            .collect()
    });

    let mut reused = Vec::with_capacity(n);
    let ptr_before = reused.as_ptr();
    pool.install(|| {
        input
            .par_iter()
            .map(|&x| x * 3 + 1)
            .collect_into_vec(&mut reused);
    });
    let ptr_after = reused.as_ptr();

    let order_preserved = indexed == expected_indexed
        && filtered == expected_filtered
        && reused == expected_indexed;

    CollectReport {
        indexed_len: indexed.len(),
        filtered_len: filtered.len(),
        reused_len: reused.len(),
        order_preserved,
        reused_same_buffer: ptr_before == ptr_after,
    }
}
