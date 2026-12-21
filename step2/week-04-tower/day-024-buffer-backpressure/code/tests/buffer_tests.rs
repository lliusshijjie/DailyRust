use w04_day024_buffer_backpressure::buffer_lab::{
    run_capacity_one_backpressure, run_worker_exit_experiment,
};

#[test]
fn capacity_one_buffer_backpressures_fourth_caller_and_preserves_order() {
    let report = run_capacity_one_backpressure();
    assert!(report.fourth_caller_backpressured);
    assert_eq!(report.started_order, vec![1, 2, 3, 4]);
    assert_eq!(report.responses, vec![10, 20, 30, 40]);
}

#[test]
fn inner_poll_ready_error_terminates_worker_and_fails_all_clones() {
    let report = run_worker_exit_experiment();
    assert!(report.both_clones_failed);
    assert!(report.first_error.contains("inner-ready-failed"));
    assert!(report.second_error.contains("inner-ready-failed"));
}
