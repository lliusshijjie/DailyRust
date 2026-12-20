use w02_day013_cancellation_and_shutdown::cancel_safety::run_cancel_unsafe_vs_safe_select;
use w02_day013_cancellation_and_shutdown::guards::run_abort_vs_detach_experiment;
use w02_day013_cancellation_and_shutdown::shutdown::run_runtime_shutdown_experiment;

fn main() {
    let ad = run_abort_vs_detach_experiment();
    println!("=== 1. abort / detach / timeout ===");
    println!("  abort(is_cancelled={}): {:?}", ad.abort_is_cancelled, ad.abort_log);
    println!("  detach               : {:?}", ad.detach_log);
    println!("  timeout(err={})    : {:?}", ad.timeout_timed_out, ad.timeout_log);

    let cs = run_cancel_unsafe_vs_safe_select();
    println!("\n=== 2. select! cancel safety ===");
    println!("  sent               : {:?}", cs.sent);
    println!(
        "  unsafe received    : {:?} (lost={:?})",
        cs.unsafe_received, cs.unsafe_dropped_item
    );
    println!("  safe received      : {:?}", cs.safe_received);

    let shut = run_runtime_shutdown_experiment();
    println!("\n=== 3. Runtime::shutdown_timeout cleanup ===");
    println!("  events: {shut:?}");
}
