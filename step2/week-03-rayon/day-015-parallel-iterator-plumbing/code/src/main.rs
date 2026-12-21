use rayon::ThreadPoolBuilder;
use rayon::prelude::*;
use std::sync::{Arc, Mutex};
use w03_day015_parallel_iterator_plumbing::unindexed::{TracedUnindexed, run_threshold_sweep};

fn main() {
    let len = 4096;
    let thresholds = [1, 64, 256, 1024, 4096];
    println!("=== 1. IndexedParallelIterator threshold sweep (len={len}, 4 threads) ===");
    for row in run_threshold_sweep(len, &thresholds) {
        println!(
            "  min_len={:<4} | splits={:<5} | sum={}",
            row.min_len, row.splits, row.sum
        );
        for ev in &row.sample_events {
            println!(
                "    {} [{}..{}] mid={} thread={:?}",
                ev.kind, ev.start, ev.end, ev.mid, ev.thread_index
            );
        }
    }

    let pool = ThreadPoolBuilder::new().num_threads(4).build().unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let chunks = vec![0..100, 100..250, 250..400, 400..512];
    let sum: usize = pool.install(|| TracedUnindexed::new(chunks, Arc::clone(&log)).sum());
    let events = log.lock().unwrap();
    println!(
        "\n=== 2. UnindexedProducer (bridge_unindexed) ===\n  sum={sum} | splits={}",
        events.len()
    );
    for ev in events.iter().take(4) {
        println!(
            "    {} [{}..{}] mid={} thread={:?}",
            ev.kind, ev.start, ev.end, ev.mid, ev.thread_index
        );
    }
}
