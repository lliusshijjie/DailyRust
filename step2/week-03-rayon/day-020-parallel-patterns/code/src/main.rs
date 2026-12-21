use w03_day020_parallel_patterns::patterns_lab::{
    run_nested_parallel_experiment, run_oversplitting_experiment, run_pool_isolation_experiment,
    run_shared_write_vs_fold_experiment,
};

fn main() {
    let nested = run_nested_parallel_experiment();
    println!("=== 1. nested parallelism ===");
    println!("  {nested:?}");

    let cont = run_shared_write_vs_fold_experiment(16_384);
    println!("\n=== 2. shared write vs fold+reduce (n=16384) ===");
    println!(
        "  mutex : {} ops, {}us, sum={}",
        cont.mutex_ops, cont.mutex_us, cont.mutex_sum
    );
    println!(
        "  atomic: {} ops, {}us, sum={}",
        cont.atomic_ops, cont.atomic_us, cont.atomic_sum
    );
    println!(
        "  fold  : {} merges, {}us, sum={}",
        cont.fold_merges, cont.fold_us, cont.fold_sum
    );

    let gran = run_oversplitting_experiment(8_192);
    println!("\n=== 3. oversplitting vs coarse granularity (n=8192) ===");
    println!(
        "  max_len(1)   chunks={} | min_len(1024) chunks={}",
        gran.fine_chunks, gran.coarse_chunks
    );

    let iso = run_pool_isolation_experiment();
    println!("\n=== 4. custom pool isolation ===");
    println!("  {iso:?}");
}
