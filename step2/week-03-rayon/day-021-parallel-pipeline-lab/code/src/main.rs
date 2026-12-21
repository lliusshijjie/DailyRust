use w03_day021_parallel_pipeline_lab::benchmark::run_speedup_matrix;

fn main() {
    println!("=== deterministic parallel map/reduce matrix (32768 items) ===");
    let rows = run_speedup_matrix();
    let expected = rows[0].digest;
    for r in &rows {
        assert_eq!(r.digest, expected);
        println!(
            "  thr={} thrsh={:<4} | {:>6}us ({:.2}x) | splits={:<3} leaves={:<3} stolen={:<2} workers={} | hash={:#018x}",
            r.threads,
            r.threshold,
            r.elapsed_us,
            r.speedup_vs_1t,
            r.stats.splits,
            r.stats.leaf_tasks,
            r.stats.stolen_tasks,
            r.stats.distinct_workers,
            r.digest.hash
        );
    }
}
