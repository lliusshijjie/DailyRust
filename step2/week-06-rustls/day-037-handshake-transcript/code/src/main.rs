use w06_day037_handshake_transcript::{
    TamperMode, content_type_name, handshake_msg_name, run_transcript_experiment,
};

fn main() {
    for mode in [
        TamperMode::None,
        TamperMode::CorruptClientFinished,
        TamperMode::CorruptServerHelloRandom,
    ] {
        let out = run_transcript_experiment(mode);
        println!("=== Mode: {:?} ===", out.mode);
        println!(
            "Plaintext handshake transcript SHA-256: {}",
            out.plaintext_transcript_sha256
        );
        for rec in &out.flights {
            let hs: Vec<&str> = rec
                .handshake_types
                .iter()
                .map(|m| handshake_msg_name(*m))
                .collect();
            println!(
                "  flight={} {} {:<16} len={:<4} hs={:?} rec={} tr={} tampered={}",
                rec.flight,
                rec.direction,
                content_type_name(rec.content_type),
                rec.payload_len,
                hs,
                rec.record_sha256,
                rec.transcript_sha256,
                rec.tampered
            );
        }
        println!(
            "  first_rejected_flight={:?} by={:?} alert={:?}",
            out.first_rejected_flight, out.rejected_by, out.observed_alert
        );
        println!(
            "  client_err={:?} server_err={:?}",
            out.client_error, out.server_error
        );
        println!();
    }
}
