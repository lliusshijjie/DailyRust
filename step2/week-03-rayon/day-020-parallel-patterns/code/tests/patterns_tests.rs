use w03_day020_parallel_patterns::patterns_lab::{
    run_nested_parallel_experiment, run_oversplitting_experiment, run_pool_isolation_experiment,
    run_shared_write_vs_fold_experiment,
};

#[test]
fn nested_parallelism_matches_flat_without_deadlock() {
    let report = run_nested_parallel_experiment();
    assert!(report.matched);
    assert_eq!(report.nested_sum, (0u64..256).sum::<u64>());
}

#[test]
fn fold_reduce_matches_shared_writes_with_far_fewer_merges() {
    let n = 4096;
    let report = run_shared_write_vs_fold_experiment(n);
    assert_eq!(report.mutex_sum, report.expected_sum);
    assert_eq!(report.atomic_sum, report.expected_sum);
    assert_eq!(report.fold_sum, report.expected_sum);
    assert_eq!(report.mutex_ops, n);
    assert_eq!(report.atomic_ops, n);
    assert!(report.fold_merges < report.mutex_ops);
}

#[test]
fn max_len_one_creates_far_more_chunks_than_min_len_1024() {
    let report = run_oversplitting_experiment(4096);
    assert_eq!(report.fine_sum, report.expected_sum);
    assert_eq!(report.coarse_sum, report.expected_sum);
    assert!(report.fine_chunks > report.coarse_chunks);
}

#[test]
fn dedicated_pool_finishes_while_busy_pool_is_saturated() {
    let report = run_pool_isolation_experiment();
    assert_eq!(report.busy_pool_saturated_workers, 2);
    assert_eq!(report.urgent_done_while_busy, 8);
    assert_eq!(report.global_pool_sanity_sum, (0u64..100).sum::<u64>());
}
