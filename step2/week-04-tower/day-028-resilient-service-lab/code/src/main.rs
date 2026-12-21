use w04_day028_resilient_service_lab::scenarios::{
    run_eviction_and_shed_scenario, run_healthy_skew_scenario, run_slow_timeout_scenario,
    run_transient_retry_scenario,
};

fn main() {
    println!("=== 1. healthy latency skew (P2C + PeakEWMA) ===");
    println!("  {:?}", run_healthy_skew_scenario());

    println!("\n=== 2. transient retry recovery (Retry + TpsBudget) ===");
    println!("  {:?}", run_transient_retry_scenario());

    println!("\n=== 3. slow stall timeout & permit recovery ===");
    println!("  {:?}", run_slow_timeout_scenario());

    let (m, after_evict) = run_eviction_and_shed_scenario();
    println!("\n=== 4. endpoint eviction + LoadShed ===");
    println!("  after_evict_good={after_evict} | metrics={m:?}");
}
