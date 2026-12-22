use w06_day041_buffered_and_unbuffered::{compare_paths, run_unbuffered};

#[test]
fn stream_owned_and_unbuffered_match_under_partial_io() {
    let payload: Vec<u8> = (0..3072).map(|i| ((i * 13) % 256) as u8).collect();
    for chunk in [19usize, 37] {
        let r = compare_paths(&payload, chunk, 64);
        assert!(r.stream_owned.closed_cleanly);
        assert!(r.unbuffered.closed_cleanly);
        assert_eq!(r.stream_owned.buffer_resizes, 0);
        assert!(
            r.unbuffered.buffer_resizes > 0,
            "small initial buffer must exercise InsufficientSize resizing"
        );
        assert!(r.unbuffered.decrypted_records_in_place >= 6);
        assert!(r.stream_owned.would_block_calls > 0);
        assert!(r.unbuffered.would_block_calls > 0);
    }
}

#[test]
fn unbuffered_with_generous_initial_buffer_avoids_resizing() {
    let payload = b"no-resize-payload-0123456789";
    let m = run_unbuffered(payload, 64, 16 * 1024);
    assert!(m.closed_cleanly);
    assert_eq!(m.buffer_resizes, 0);
    assert!(m.decrypted_records_in_place >= 2);
}
