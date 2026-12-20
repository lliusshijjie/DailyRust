use w02_day012_blocking_pool::blocking_lab::{
    run_saturated_pool_experiment, run_shutdown_timeout_experiment,
};

#[test]
fn async_workers_keep_making_progress_when_blocking_pool_is_full() {
    let report = run_saturated_pool_experiment();
    assert_eq!(report.max_blocking_concurrency, 2);
    assert_eq!(report.total_blocking_completed, 4);
    assert_eq!(report.async_completed_while_blocked, 20);
}

#[test]
fn shutdown_timeout_bounds_wait_for_stuck_blocking_task() {
    let report = run_shutdown_timeout_experiment();
    assert!(
        report.elapsed_ms < 1000,
        "shutdown_timeout(60ms) waited too long: {}ms",
        report.elapsed_ms
    );
    assert!(report.blocking_finished_after_release);
}
