use w05_day033_readers_and_savepoints::reclaim_and_savepoints::{
    run_persistent_savepoint_restart_experiment, run_reader_reclamation_experiment,
};

fn main() {
    let rec = run_reader_reclamation_experiment();
    println!("=== 1. long reader pinning & reclamation ===");
    println!("  {rec:?}");

    let sp = run_persistent_savepoint_restart_experiment();
    println!("\n=== 2. persistent savepoint across restart ===");
    println!("  {sp:?}");
}
