use w05_day032_commit_crash_safety::crash_lab::run_commit_crash_experiment;

fn main() {
    for two_phase in [false, true] {
        println!("=== commit crash cut-points (two_phase={two_phase}) ===");
        for r in run_commit_crash_experiment(two_phase) {
            println!(
                "  #{:02} {:<36} | {:?} | integrity={}",
                r.seq, r.op_desc, r.state, r.integrity_ok
            );
        }
        println!();
    }
}
