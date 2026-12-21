use w04_day027_load_balancing_discovery::balance_lab::{
    run_dynamic_membership_change, run_p2c_latency_skew, run_unready_endpoint_isolation,
};

fn main() {
    let skew = run_p2c_latency_skew();
    println!("=== 1. P2C + PeakEWMA latency skew (5ms vs 200ms) ===");
    println!("  {skew:?}");

    let iso = run_unready_endpoint_isolation();
    println!("\n=== 2. ReadyCache unready endpoint isolation ===");
    println!("  {iso:?}");

    let mem = run_dynamic_membership_change();
    println!("\n=== 3. Dynamic discovery insert/remove ===");
    println!("  {mem:?}");
}
