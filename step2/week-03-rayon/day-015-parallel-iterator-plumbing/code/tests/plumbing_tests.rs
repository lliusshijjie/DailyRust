use rayon::ThreadPoolBuilder;
use rayon::prelude::*;
use std::sync::{Arc, Mutex};
use w03_day015_parallel_iterator_plumbing::traced_range::TracedRange;
use w03_day015_parallel_iterator_plumbing::unindexed::{TracedUnindexed, run_threshold_sweep};

#[test]
fn indexed_splits_respect_min_len_bounds_and_sum_stays_exact() {
    let len = 2048;
    let expected_sum: usize = (0..len).sum();
    let rows = run_threshold_sweep(len, &[1, 64, 512, len]);

    for row in &rows {
        assert_eq!(row.sum, expected_sum);
        // 任何二分裂树上叶子长度 >= min_len，因此拆分数严格不超过 (len / min_len) - 1。
        let max_splits = (len / row.min_len).saturating_sub(1);
        assert!(
            row.splits <= max_splits,
            "min_len={} produced {} splits > max_splits={}",
            row.min_len,
            row.splits,
            max_splits
        );
    }
    assert!(rows[0].splits > 0);
    assert_eq!(rows[3].splits, 0);
}

#[test]
fn indexed_iterator_supports_zip_and_enumerate() {
    let pool = ThreadPoolBuilder::new().num_threads(2).build().unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let right: Vec<usize> = (10..110).collect();

    let pairs: Vec<(usize, (usize, &usize))> = pool.install(|| {
        TracedRange::new(0, 100, 16, Arc::clone(&log))
            .zip(right.par_iter())
            .enumerate()
            .collect()
    });
    assert_eq!(pairs.len(), 100);
    assert_eq!(pairs[0], (0, (0, &10)));
    assert_eq!(pairs[99], (99, (99, &109)));
}

#[test]
fn unindexed_producer_splits_and_computes_exact_sum() {
    let pool = ThreadPoolBuilder::new().num_threads(4).build().unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let chunks = vec![0..50, 50..120, 120..200, 200..256];
    let expected: usize = (0..256).sum();

    let sum: usize = pool.install(|| TracedUnindexed::new(chunks, Arc::clone(&log)).sum());
    assert_eq!(sum, expected);
    let events = log.lock().unwrap();
    assert!(!events.is_empty());
    assert!(events.iter().all(|e| e.kind == "unindexed_split"));
}
