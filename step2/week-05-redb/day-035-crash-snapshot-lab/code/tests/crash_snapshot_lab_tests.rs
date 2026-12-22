use w05_day035_crash_snapshot_lab::combined_lab::run_combined_recovery_experiment;
use w05_day035_crash_snapshot_lab::matrix::{CommitMode, run_crash_snapshot_matrix};

#[test]
fn crash_snapshot_matrix_has_zero_invalid_states_for_1pc_and_2pc() {
    for mode in [CommitMode::OnePhase, CommitMode::TwoPhase] {
        let r = run_crash_snapshot_matrix(mode);
        assert!(r.total_cut_points >= 2);
        assert!(r.old_consistent >= 1);
        assert!(r.new_consistent >= 1);
        assert_eq!(r.invalid_count, 0, "unexpected invalid cut-point: {r:?}");
        assert_eq!(r.old_consistent + r.new_consistent, r.total_cut_points);
        assert!(r.header_writes >= 1);
        assert!(r.syncs >= 1);
    }
}

#[test]
fn combined_savepoint_rollback_reclaims_space_and_passes_integrity() {
    let r = run_combined_recovery_experiment();
    assert_eq!(r.reader_saw_v1_sum, 10_000);
    assert_eq!(r.restored_sum, 10_000);
    assert!(r.pinned_peak_pages > r.baseline_pages);
    assert!(r.after_restore_and_compact_pages < r.pinned_peak_pages);
    assert!(r.integrity_ok);
}
