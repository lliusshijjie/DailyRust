use w02_day009_multi_thread_scheduler::scheduler_lab::{
    run_injection_queue_experiment, run_work_stealing_experiment,
};

#[test]
fn idle_worker_steals_short_tasks_before_long_task_finishes() {
    let report = run_work_stealing_experiment();
    assert_eq!(report.distinct_workers, 2);
    assert!(
        report.stolen_count >= 1,
        "expected at least one short task to be stolen by the second worker"
    );
    assert!(
        report.stolen_before_long >= 1,
        "expected stolen task to finish while owner worker was blocked in long task"
    );
    assert_eq!(report.records.len(), 9);
}

#[test]
fn injection_queue_completes_all_externally_spawned_tasks() {
    let report = run_injection_queue_experiment();
    let total_ran: usize = report.per_worker.values().sum();
    assert_eq!(total_ran, report.total_tasks);
    assert!(!report.per_worker.is_empty());
}
