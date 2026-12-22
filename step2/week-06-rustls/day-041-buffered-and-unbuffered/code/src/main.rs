use w06_day041_buffered_and_unbuffered::compare_paths;

fn main() {
    let payload: Vec<u8> = (0..4096).map(|i| (i % 251) as u8).collect();
    for chunk in [37usize, 512] {
        let report = compare_paths(&payload, chunk, 64);
        println!("=== payload={}B, max_io_chunk={}B ===", report.payload_len, chunk);
        for m in [report.stream_owned, report.unbuffered] {
            println!(
                "  {:<12} reads={:<4} writes={:<4} would_block={:<4} peak_wire={:<5} resizes={:<2} peak_in={:<5} peak_out={:<5} in_place_recs={} closed={}",
                m.path,
                m.transport_read_calls,
                m.transport_write_calls,
                m.would_block_calls,
                m.peak_wire_bytes,
                m.buffer_resizes,
                m.peak_caller_in_buf,
                m.peak_caller_out_buf,
                m.decrypted_records_in_place,
                m.closed_cleanly
            );
            println!("    ownership: {}", m.ownership_model);
        }
    }
}
