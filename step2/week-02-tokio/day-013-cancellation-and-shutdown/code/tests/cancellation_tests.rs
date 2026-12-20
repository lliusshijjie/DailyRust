use w02_day013_cancellation_and_shutdown::cancel_safety::run_cancel_unsafe_vs_safe_select;
use w02_day013_cancellation_and_shutdown::guards::run_abort_vs_detach_experiment;
use w02_day013_cancellation_and_shutdown::shutdown::run_runtime_shutdown_experiment;

#[test]
fn abort_detach_and_timeout_trigger_expected_drop_order() {
    let report = run_abort_vs_detach_experiment();
    assert!(report.abort_is_cancelled);
    assert_eq!(
        report.abort_log,
        vec!["enter:aborted-task", "drop:aborted-task"]
    );

    assert_eq!(
        report.detach_log,
        vec![
            "enter:detached-task",
            "drop_join_handle",
            "finish:detached-task",
            "drop:detached-task",
        ]
    );

    assert!(report.timeout_timed_out);
    assert_eq!(
        report.timeout_log,
        vec!["enter:timed-out-fut", "drop:timed-out-fut"]
    );
}

#[test]
fn cancel_unsafe_select_drops_item_while_cancel_safe_preserves_all() {
    let report = run_cancel_unsafe_vs_safe_select();
    assert_eq!(report.unsafe_dropped_item, Some(1));
    assert_eq!(report.unsafe_received, vec![2, 3]);
    assert_eq!(report.safe_received, report.sent);
}

#[test]
fn shutdown_timeout_drops_pending_async_task_guard() {
    let log = run_runtime_shutdown_experiment();
    assert_eq!(
        log,
        vec!["enter:async-svc", "call:shutdown_timeout", "drop:async-svc"]
    );
}
