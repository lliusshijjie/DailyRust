use w04_day027_load_balancing_discovery::balance_lab::{
    run_dynamic_membership_change, run_p2c_latency_skew, run_unready_endpoint_isolation,
};

#[test]
fn p2c_prefers_low_latency_endpoint_under_peak_ewma() {
    let report = run_p2c_latency_skew();
    assert_eq!(report.fast_hits + report.slow_hits, 30);
    assert!(
        report.fast_hits > report.slow_hits,
        "expected fast endpoint to receive more traffic: {report:?}"
    );
}

#[test]
fn ready_cache_isolates_unready_endpoint() {
    let report = run_unready_endpoint_isolation();
    assert_eq!(report.ready_hits, 10);
    assert_eq!(report.stuck_hits, 0);
}

#[test]
fn dynamic_discovery_routes_traffic_away_from_removed_endpoint() {
    let report = run_dynamic_membership_change();
    assert_eq!(report.ep_a_before, 4);
    assert_eq!(report.ep_a_after_delta, 0);
    assert_eq!(report.ep_b_after, 6);
}
