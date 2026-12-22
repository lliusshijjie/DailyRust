use w05_day029_transactions_mvcc::mvcc_lab::{
    run_mvcc_visibility_experiment, run_reader_pinning_experiment,
};

#[test]
fn mvcc_snapshots_isolate_commits_and_hide_aborted_writes() {
    let r = run_mvcc_visibility_experiment();
    assert_eq!(r.snap1_k1.as_deref(), Some("v1"));
    assert_eq!(r.snap1_k3, None);
    assert_eq!(r.snap2_k1.as_deref(), Some("v1-updated"));
    assert_eq!(r.snap2_k3.as_deref(), Some("v3"));
    assert_eq!(r.after_abort_k1.as_deref(), Some("v1-updated"));
    assert_eq!(r.after_abort_k4, None);
    assert_eq!(r.reader_saw_before.as_deref(), Some("v1-updated"));
    assert_eq!(r.reader_saw_after_commits.as_deref(), Some("v1-updated"));
    assert_eq!(r.latest_after_commits.as_deref(), Some("rev-5"));
}

#[test]
fn long_reader_pins_old_pages_and_releasing_prevents_unbounded_growth() {
    let pin = run_reader_pinning_experiment();
    assert!(pin.pinned_peak_pages > pin.baseline_pages);
    assert!(pin.after_release_pages <= pin.pinned_peak_pages);
}
