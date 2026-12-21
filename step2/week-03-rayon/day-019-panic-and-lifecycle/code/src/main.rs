use w03_day019_panic_and_lifecycle::lifecycle_lab::{
    run_pool_drop_lifecycle_experiment, run_scope_panic_latch_experiment,
    run_spawn_panic_handler_experiment,
};

fn main() {
    let s = run_scope_panic_latch_experiment();
    println!("=== 1. scope panic + ScopeLatch ===");
    println!(
        "  panic_caught={} siblings={} drops={}",
        s.panic_caught, s.siblings_completed, s.drop_count
    );

    let p = run_spawn_panic_handler_experiment();
    println!("\n=== 2. spawn panic_handler ===");
    println!(
        "  handler_called={} msg={:?} sibling_completed={}",
        p.handler_called, p.panic_message, p.sibling_completed
    );

    let d = run_pool_drop_lifecycle_experiment();
    println!("\n=== 3. pool drop lifecycle ===");
    println!(
        "  started={} exited={} active_jobs_finished={} drops={}",
        d.started_threads, d.exited_threads, d.active_jobs_finished, d.drops_completed
    );
}
