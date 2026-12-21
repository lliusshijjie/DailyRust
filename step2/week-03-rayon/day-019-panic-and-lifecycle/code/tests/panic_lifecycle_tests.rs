use w03_day019_panic_and_lifecycle::lifecycle_lab::{
    run_pool_drop_lifecycle_experiment, run_scope_panic_latch_experiment,
    run_spawn_panic_handler_experiment,
};

#[test]
fn scope_latch_waits_for_siblings_and_runs_all_drops_on_panic() {
    let report = run_scope_panic_latch_experiment();
    assert!(report.panic_caught);
    assert_eq!(report.siblings_completed, 3);
    assert_eq!(report.drop_count, 4);
}

#[test]
fn panic_handler_captures_fire_and_forget_spawn_panic() {
    let report = run_spawn_panic_handler_experiment();
    assert!(report.handler_called);
    assert_eq!(report.panic_message.as_deref(), Some("bg-boom"));
    assert!(report.sibling_completed);
}

#[test]
fn dropping_pool_lets_active_jobs_finish_and_exits_all_workers() {
    let report = run_pool_drop_lifecycle_experiment();
    assert_eq!(report.started_threads, 3);
    assert_eq!(report.exited_threads, 3);
    assert_eq!(report.active_jobs_finished, 3);
    assert_eq!(report.drops_completed, 3);
}
