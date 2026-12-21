use w03_day018_bridge_and_overhead::bench_scan::run_size_thread_scan;
use w03_day018_bridge_and_overhead::collect_compare::run_collect_comparison;

fn main() {
    let sizes = [64, 1_024, 16_384];
    let threads = [1, 2, 4];
    println!("=== 1. serial vs parallel scan (32 mix rounds) ===");
    for row in run_size_thread_scan(&sizes, &threads, 32) {
        println!(
            "  size={:<6} threads={} | serial={:>6}us par={:>6}us speedup={:.2}x match={}",
            row.size, row.threads, row.serial_us, row.parallel_us, row.speedup, row.checksum_match
        );
    }

    let col = run_collect_comparison(8_192);
    println!("\n=== 2. collect paths comparison ===");
    println!("  {col:?}");
}
