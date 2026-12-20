use tokio::runtime::Builder;
use w02_day008_future_task_waker::lifecycle::{
    run_abort_trace, run_detach_on_drop_trace, run_manual_waker_trace, run_yield_once_trace,
};

fn main() {
    let rt = Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("build current_thread runtime");

    let (val, waker_log) = run_manual_waker_trace(&rt);
    println!("=== 1. manual waker trace (output={val}) ===");
    for e in waker_log {
        println!("  {e}");
    }

    let detach_log = run_detach_on_drop_trace(&rt);
    println!("\n=== 2. JoinHandle drop (detach) trace ===");
    for e in detach_log {
        println!("  {e}");
    }

    let (cancelled, abort_log) = run_abort_trace(&rt);
    println!("\n=== 3. JoinHandle::abort trace (is_cancelled={cancelled}) ===");
    for e in abort_log {
        println!("  {e}");
    }

    let yield_log = run_yield_once_trace(&rt);
    println!("\n=== 4. YieldOnce self-wake trace ===");
    for e in yield_log {
        println!("  {e}");
    }
}
