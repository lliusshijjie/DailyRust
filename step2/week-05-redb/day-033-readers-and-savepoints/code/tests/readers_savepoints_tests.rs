use w05_day033_readers_and_savepoints::reclaim_and_savepoints::{
    run_persistent_savepoint_restart_experiment, run_reader_reclamation_experiment,
};

#[test]
fn releasing_long_reader_allows_reclamation_and_compaction() {
    let r = run_reader_reclamation_experiment();
    assert!(r.pinned_peak_pages > r.baseline_pages);
    assert!(r.after_drop_pages < r.pinned_peak_pages);
    assert!(r.after_compact_file_len <= r.pinned_file_len);
}

#[test]
fn persistent_savepoint_survives_restart_and_restores_old_state() {
    let sp = run_persistent_savepoint_restart_experiment();
    assert!(sp.listed_after_restart);
    assert_eq!(sp.restored_config.as_deref(), Some("v1"));
    assert_eq!(sp.restored_count.as_deref(), Some("10"));
    assert!(sp.extra_removed);
    assert!(sp.deleted_ok);
}
