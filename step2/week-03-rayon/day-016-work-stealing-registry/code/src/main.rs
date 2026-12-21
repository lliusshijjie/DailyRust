use w03_day016_work_stealing_registry::registry_lab::{
    run_sleep_wakeup_experiment, run_work_stealing_experiment,
};

fn main() {
    for n in [2usize, 4] {
        let report = run_work_stealing_experiment(n);
        println!("=== work stealing ({n} threads) ===");
        println!(
            "  owner=w{} | stolen={} | stolen_before_long={} | distinct_workers={}",
            report.owner_idx, report.stolen_count, report.stolen_before_long, report.distinct_workers
        );
        for rec in report.records.iter().take(6) {
            println!(
                "    task#{:02} -> w{} (stolen={}, before_long_done={})",
                rec.task_id, rec.worker_idx, rec.stolen, rec.before_long_done
            );
        }
    }

    let wake = run_sleep_wakeup_experiment(4);
    println!("\n=== sleep / wakeup (4 threads) ===");
    println!(
        "  started_workers={} | wave1_sum={} | woken_workers={:?}",
        wake.started_workers, wake.wave1_sum, wake.woken_workers
    );
}
