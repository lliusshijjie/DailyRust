use w05_day029_transactions_mvcc::mvcc_lab::{
    run_mvcc_visibility_experiment, run_reader_pinning_experiment,
};

fn main() {
    let mvcc = run_mvcc_visibility_experiment();
    println!("=== 1. MVCC snapshot isolation & abort ===");
    println!("  {mvcc:?}");

    let pin = run_reader_pinning_experiment();
    println!("\n=== 2. long reader page pinning ===");
    println!("  {pin:?}");
}
