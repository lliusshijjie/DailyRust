use w05_day035_crash_snapshot_lab::combined_lab::run_combined_recovery_experiment;
use w05_day035_crash_snapshot_lab::matrix::{CommitMode, run_crash_snapshot_matrix};

fn main() {
    println!("=== 1. crash snapshot matrix (1PC vs 2PC) ===");
    for mode in [CommitMode::OnePhase, CommitMode::TwoPhase] {
        let report = run_crash_snapshot_matrix(mode);
        println!("  {report:?}");
    }

    println!("\n=== 2. combined reader pinning + savepoint rollback + compaction ===");
    println!("  {:?}", run_combined_recovery_experiment());
}
