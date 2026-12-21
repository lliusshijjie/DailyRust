use w04_day025_limits_and_timeouts::limits_lab::{
    run_concurrency_queue_vs_load_shed, run_rate_limit_schedule, run_timeout_releases_permits,
};

fn main() {
    let qvs = run_concurrency_queue_vs_load_shed();
    println!("=== 1. ConcurrencyLimit(2) queue vs LoadShed ===");
    println!("  {qvs:?}");

    let tp = run_timeout_releases_permits();
    println!("\n=== 2. Timeout(50ms) releases concurrency permits ===");
    println!("  {tp:?}");

    let rl = run_rate_limit_schedule();
    println!("\n=== 3. RateLimit(2 per 100ms) schedule ===");
    println!("  timestamps: {rl:?} ms");
}
