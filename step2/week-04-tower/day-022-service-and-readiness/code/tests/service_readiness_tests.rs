use w04_day022_service_and_readiness::delayed_service::{
    ServiceError, run_contract_violation, run_delayed_ready_baseline, run_ready_error_and_oneshot,
};

#[test]
fn delayed_ready_baseline_waits_then_calls() {
    let (res, log, ms) = run_delayed_ready_baseline();
    assert_eq!(res, Ok("ack:ping".to_string()));
    assert_eq!(ms, 25);
    assert_eq!(log, vec!["poll_ready:Pending", "poll_ready:Ok", "call:ping"]);
}

#[test]
fn calling_before_poll_ready_returns_contract_violation() {
    let (res, log) = run_contract_violation();
    assert_eq!(res, Err(ServiceError::NotReadyContractViolation));
    assert_eq!(log, vec!["call:contract_violation"]);
}

#[test]
fn oneshot_propagates_poll_ready_error_without_calling_service() {
    let (ok_res, ok_log, err_res, err_log) = run_ready_error_and_oneshot();
    assert_eq!(ok_res, Ok("ack:hello".to_string()));
    assert_eq!(
        ok_log,
        vec!["poll_ready:Pending", "poll_ready:Ok", "call:hello"]
    );

    assert_eq!(err_res, Err(ServiceError::UpstreamUnavailable("backend-down")));
    assert_eq!(err_log, vec!["poll_ready:Err"]);
}
