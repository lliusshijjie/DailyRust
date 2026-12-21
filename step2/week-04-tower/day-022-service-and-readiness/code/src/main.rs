use w04_day022_service_and_readiness::delayed_service::{
    run_contract_violation, run_delayed_ready_baseline, run_ready_error_and_oneshot,
};

fn main() {
    let (res, log, ms) = run_delayed_ready_baseline();
    println!("=== 1. delayed ready baseline ({ms}ms) ===");
    println!("  res={res:?} | log={log:?}");

    let (bad_res, bad_log) = run_contract_violation();
    println!("\n=== 2. contract violation (call without poll_ready) ===");
    println!("  res={bad_res:?} | log={bad_log:?}");

    let (ok_res, ok_log, err_res, err_log) = run_ready_error_and_oneshot();
    println!("\n=== 3. oneshot healthy vs poll_ready error ===");
    println!("  healthy: res={ok_res:?} | log={ok_log:?}");
    println!("  failing: res={err_res:?} | log={err_log:?}");
}
