use tokio::time::MissedTickBehavior;
use w02_day011_timers::timer_lab::{run_missed_tick_comparison, run_sleep_and_reset_experiment};

fn main() {
    let report = run_sleep_and_reset_experiment();
    println!("=== 1. Sleep / reset / cancel / timeout (paused clock) ===");
    println!("  initial_sleep_ms      : {}", report.initial_sleep_ms);
    println!("  reset_sleep_ms        : {}", report.reset_sleep_ms);
    println!("  cancelled_at_ms       : {}", report.cancelled_at_ms);
    println!("  timeout_ok            : {}", report.timeout_ok);
    println!("  timeout_err_elapsed_ms: {}", report.timeout_err_elapsed_ms);

    println!("\n=== 2. Interval missed-tick policies (100ms period, 350ms stall) ===");
    for (name, policy) in [
        ("Burst", MissedTickBehavior::Burst),
        ("Delay", MissedTickBehavior::Delay),
        ("Skip ", MissedTickBehavior::Skip),
    ] {
        let ticks = run_missed_tick_comparison(policy);
        println!("  {name}: {ticks:?} ms");
    }
}
