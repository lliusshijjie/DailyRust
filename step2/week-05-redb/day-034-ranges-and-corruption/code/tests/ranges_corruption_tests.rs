use w05_day034_ranges_and_corruption::range_and_corrupt::{
    run_corruption_detection_experiment, run_range_oracle_experiment,
};

#[test]
fn custom_metric_key_ranges_match_btreemap_and_type_mismatch_errors() {
    let r = run_range_oracle_experiment();
    assert_eq!(r.total_entries, 120);
    assert!(r.full_match);
    assert!(r.half_open_match);
    assert!(r.inclusive_match);
    assert!(r.reverse_match);
    assert!(r.type_mismatch_error.contains("metrics"));
}

#[test]
fn corruption_in_magic_slots_or_data_page_is_detected() {
    let c = run_corruption_detection_experiment();
    assert!(c.magic_corrupt_rejected);
    assert!(c.both_slots_corrupt_rejected);
    assert!(c.data_page_corrupt_rejected);
}
