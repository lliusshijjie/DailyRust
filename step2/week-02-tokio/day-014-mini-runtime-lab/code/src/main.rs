use std::time::Duration;
use w02_day014_mini_runtime_lab::compare::run_all_comparisons;
use w02_day014_mini_runtime_lab::runtime::MiniRuntime;

fn main() {
    println!("=== MiniRuntime vs Tokio current_thread ===");
    for row in run_all_comparisons() {
        let tag = if row.matched { "MATCH" } else { "DIFF " };
        println!(
            "[{tag}] {:<28} | mini={} | tokio={}",
            row.scenario, row.mini_result, row.tokio_result
        );
    }

    let rt = MiniRuntime::new();
    let val = rt.block_on(async {
        let s = rt.sleep(Duration::from_millis(5));
        let h = rt.spawn(async move {
            s.await;
            42
        });
        h.await.unwrap()
    });
    println!("\nMiniRuntime demo output={val}, stats={:?}", rt.stats());
}
