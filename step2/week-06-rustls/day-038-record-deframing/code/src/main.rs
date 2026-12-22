use w06_day038_record_deframing::{
    inject_invalid_content_type, inject_oversized_record, probe_truncated_record_buffering,
    run_chunked_session,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let payload: Vec<u8> = (0..20 * 1024).map(|i| (i % 251) as u8).collect();
    for chunk in [1usize, 7, 4096] {
        let (got, m) = run_chunked_session(chunk, &payload)?;
        assert_eq!(got, payload);
        println!(
            "chunk={:<4} read_tls={:<6} process={:<6} buffered={:<6} deliveries={:<4} records={:<3} wire_bytes={}",
            m.chunk_size,
            m.read_tls_calls,
            m.process_calls,
            m.partial_buffered_steps,
            m.plaintext_deliveries,
            m.tls_record_count,
            m.total_wire_bytes
        );
    }

    let over = inject_oversized_record();
    println!(
        "oversized: fail_at_byte={} err={:?} peer_alert={:?}",
        over.fail_at_byte, over.receiver_error, over.peer_alert
    );
    let bad_ct = inject_invalid_content_type();
    println!(
        "invalid_ct: fail_at_byte={} err={:?} peer_alert={:?}",
        bad_ct.fail_at_byte, bad_ct.receiver_error, bad_ct.peer_alert
    );
    let trunc = probe_truncated_record_buffering(b"split-record-payload");
    println!(
        "truncated: record_len={} split_at={} pt_before={} recovered_len={}",
        trunc.record_len,
        trunc.split_at,
        trunc.buffered_plaintext_before_completion,
        trunc.recovered_after_completion.len()
    );
    Ok(())
}
