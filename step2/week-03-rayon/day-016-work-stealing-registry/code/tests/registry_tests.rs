use w03_day016_work_stealing_registry::registry_lab::{
    run_sleep_wakeup_experiment, run_work_stealing_experiment,
};

#[test]
fn stealing_happens_on_two_and_four_thread_pools() {
    for n in [2usize, 4] {
        let report = run_work_stealing_experiment(n);
        assert_eq!(report.num_threads, n);
        assert_eq!(report.records.len(), 16);
        assert!(report.stolen_count >= 1, "expected stealing on {n} threads");
        assert!(
            report.stolen_before_long >= 1,
            "expected stolen task to finish before owner long task released on {n} threads"
        );
        assert!(report.distinct_workers >= 2);
    }
}

#[test]
fn all_workers_wake_up_after_idle_sleep() {
    let wake = run_sleep_wakeup_experiment(4);
    assert_eq!(wake.started_workers, 4);
    assert_eq!(wake.wave1_sum, (0u64..10_000).sum::<u64>());
    assert_eq!(wake.woken_workers, vec![0, 1, 2, 3]);
}
