use w04_day028_resilient_service_lab::scenarios::{
    run_eviction_and_shed_scenario, run_healthy_skew_scenario, run_slow_timeout_scenario,
    run_transient_retry_scenario,
};

#[test]
fn healthy_skew_succeeds_and_favors_fast_endpoint() {
    let m = run_healthy_skew_scenario();
    assert_eq!(m.succeeded, m.total_requests);
    assert_eq!(m.retried, 0);
    let fast = m.per_endpoint_hits.get("fast").copied().unwrap_or(0);
    let slow = m.per_endpoint_hits.get("slow").copied().unwrap_or(0);
    assert_eq!(fast + slow, m.total_requests);
    assert!(fast > slow, "expected fast > slow, got {m:?}");
}

#[test]
fn transient_errors_recover_via_retry_budget() {
    let m = run_transient_retry_scenario();
    assert_eq!(m.succeeded, 5);
    assert!(m.retried >= 5);
    assert_eq!(m.failed, 0);
}

#[test]
fn slow_request_times_out_and_subsequent_request_succeeds() {
    let m = run_slow_timeout_scenario();
    assert_eq!(m.timed_out, 1);
    assert_eq!(m.succeeded, 1);
}

#[test]
fn evicted_endpoint_receives_no_traffic_and_overload_sheds_requests() {
    let (m, after_evict_good) = run_eviction_and_shed_scenario();
    assert_eq!(after_evict_good, 4);
    assert_eq!(m.per_endpoint_hits.get("ep-bad").copied().unwrap_or(0), 0);
    assert!(m.shed >= 1, "expected at least one shed request, got {m:?}");
}
