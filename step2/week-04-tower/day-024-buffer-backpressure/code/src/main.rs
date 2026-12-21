use w04_day024_buffer_backpressure::buffer_lab::{
    run_capacity_one_backpressure, run_worker_exit_experiment,
};

fn main() {
    let bp = run_capacity_one_backpressure();
    println!("=== 1. Buffer(bound=1) backpressure ===");
    println!("  fourth_caller_backpressured: {}", bp.fourth_caller_backpressured);
    println!("  started_order             : {:?}", bp.started_order);
    println!("  responses                 : {:?}", bp.responses);

    let exit = run_worker_exit_experiment();
    println!("\n=== 2. Buffer worker exit on inner poll_ready error ===");
    println!("  first_error       : {}", exit.first_error);
    println!("  second_error      : {}", exit.second_error);
    println!("  both_clones_failed: {}", exit.both_clones_failed);
}
