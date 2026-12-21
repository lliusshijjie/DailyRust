use w04_day026_retry_and_hedge::hedge_lab::run_hedge_experiment;
use w04_day026_retry_and_hedge::retry_lab::run_retry_and_budget_experiment;

#[test]
fn retry_recovers_transient_errors_and_budget_caps_retry_storm() {
    let report = run_retry_and_budget_experiment();
    assert_eq!(report.transient_succeeded, 6);
    assert_eq!(report.transient_backend_calls, 12);
    assert!(report.transient_clones >= 6);

    assert_eq!(report.storm_unbounded_calls, 40);
    assert!(report.storm_budgeted_calls < report.storm_unbounded_calls);
    assert!(report.storm_budget_exhausted > 0);
}

#[test]
fn hedge_cuts_tail_latency_only_for_idempotent_requests() {
    let report = run_hedge_experiment();
    assert_eq!(report.idempotent.winner, "hedged");
    assert!(report.idempotent.latency_ms < 50);
    assert_eq!(report.idempotent.backend_calls, 2);
    assert!(report.idempotent.clone_count >= 1);

    assert_eq!(report.non_idempotent.winner, "primary");
    assert_eq!(report.non_idempotent.latency_ms, 200);
    assert_eq!(report.non_idempotent.backend_calls, 1);
    assert_eq!(report.non_idempotent.clone_count, 0);
}
