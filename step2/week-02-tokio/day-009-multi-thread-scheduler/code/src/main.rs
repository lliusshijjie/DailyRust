use w02_day009_multi_thread_scheduler::scheduler_lab::{
    run_injection_queue_experiment, run_work_stealing_experiment,
};

fn main() {
    let steal = run_work_stealing_experiment();
    println!("=== 1. local queue & work stealing (2 workers) ===");
    println!(
        "owner={} | stolen={} | stolen_before_long={} | distinct_workers={}",
        steal.owner_thread, steal.stolen_count, steal.stolen_before_long, steal.distinct_workers
    );
    for r in &steal.records {
        println!(
            "  task#{:02} {:<5} {:<11} worker={} before_long={}",
            r.task_id, r.kind, r.source, r.thread_name, r.finished_before_long
        );
    }

    let inj = run_injection_queue_experiment();
    println!("\n=== 2. global injection queue ({} tasks) ===", inj.total_tasks);
    for (worker, count) in &inj.per_worker {
        println!("  {worker}: {count}");
    }
}
