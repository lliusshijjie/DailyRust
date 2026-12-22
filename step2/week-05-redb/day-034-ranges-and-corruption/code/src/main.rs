use w05_day034_ranges_and_corruption::range_and_corrupt::{
    run_corruption_detection_experiment, run_range_oracle_experiment,
};

fn main() {
    let range = run_range_oracle_experiment();
    println!("=== 1. range scan oracle vs BTreeMap ===");
    println!("  {range:?}");

    let corrupt = run_corruption_detection_experiment();
    println!("\n=== 2. corruption detection ===");
    println!("  {corrupt:?}");
}
