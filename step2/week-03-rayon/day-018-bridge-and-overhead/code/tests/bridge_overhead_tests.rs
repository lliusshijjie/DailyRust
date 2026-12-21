use w03_day018_bridge_and_overhead::bench_scan::run_size_thread_scan;
use w03_day018_bridge_and_overhead::collect_compare::run_collect_comparison;

#[test]
fn size_and_thread_scan_matches_serial_checksum_everywhere() {
    let rows = run_size_thread_scan(&[32, 512, 4096], &[1, 2, 4], 8);
    assert_eq!(rows.len(), 9);
    for row in rows {
        assert!(row.checksum_match, "mismatch for {:?}", row);
    }
}

#[test]
fn collect_paths_preserve_order_and_reuse_capacity() {
    let report = run_collect_comparison(4096);
    assert_eq!(report.indexed_len, 4096);
    assert_eq!(report.reused_len, 4096);
    assert_eq!(report.filtered_len, 1366);
    assert!(report.order_preserved);
    assert!(report.reused_same_buffer);
}
