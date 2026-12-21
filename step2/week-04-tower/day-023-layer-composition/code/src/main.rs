use w04_day023_layer_composition::layers::{
    run_layer_order_experiment, run_type_erasure_and_clone_boundary,
};

fn main() {
    let (res, log) = run_layer_order_experiment();
    println!("=== 1. ServiceBuilder L1 -> L2 -> L3 order ===");
    println!("  response: {res}");
    println!("  trace   : {log:?}");

    let (boxed, clone_err, nc_res) = run_type_erasure_and_clone_boundary();
    println!("\n=== 2. BoxCloneService & Clone readiness boundary ===");
    println!("  boxed outputs   : {boxed:?}");
    println!("  unready clone   : {clone_err:?}");
    println!("  non-clone stack : {nc_res}");
}
