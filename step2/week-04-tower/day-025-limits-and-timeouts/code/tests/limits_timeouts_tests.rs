use w04_day025_limits_and_timeouts::limits_lab::{
    run_concurrency_queue_vs_load_shed, run_rate_limit_schedule, run_timeout_releases_permits,
};

#[test]
fn concurrency_limit_queues_while_load_shed_rejects_overloaded() {
    let report = run_concurrency_queue_vs_load_shed();
    assert!(report.queued_waited);
    assert!(report.queued_third_ok);
    assert!(report.shed_rejected_overloaded);
}

#[test]
fn timeout_cancels_slow_calls_and_releases_permits_for_fast_calls() {
    let report = run_timeout_releases_permits();
    assert_eq!(report.slow_timed_out_count, 2);
    assert_eq!(report.recovered_fast_calls, 2);
    assert_eq!(report.elapsed_ms, 55);
}

#[test]
fn rate_limit_spaces_bursts_by_window() {
    assert_eq!(run_rate_limit_schedule(), vec![0, 0, 100, 100]);
}
