use w02_day012_blocking_pool::blocking_lab::{
    run_saturated_pool_experiment, run_shutdown_timeout_experiment,
};

fn main() {
    let report = run_saturated_pool_experiment();
    println!("=== 1. saturated blocking pool (max_blocking_threads=2, 4 tasks) ===");
    println!("  max_blocking_concurrency     : {}", report.max_blocking_concurrency);
    println!("  total_blocking_completed     : {}", report.total_blocking_completed);
    println!("  async_completed_while_blocked: {}", report.async_completed_while_blocked);

    let shut = run_shutdown_timeout_experiment();
    println!("\n=== 2. Runtime::shutdown_timeout(60ms) with gated blocking task ===");
    println!("  elapsed_ms                     : {}", shut.elapsed_ms);
    println!("  blocking_finished_after_release: {}", shut.blocking_finished_after_release);
}
