use rustls::{AlertDescription, Error};
use w06_day037_handshake_transcript::{Sha256, TamperMode, hex, run_transcript_experiment};

#[test]
fn sha256_matches_standard_vector() {
    let digest = hex(&Sha256::digest(b"abc"));
    assert_eq!(
        digest,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn baseline_tls13_records_client_and_server_hello_and_succeeds() {
    let out = run_transcript_experiment(TamperMode::None);
    assert!(out.first_rejected_flight.is_none());
    assert!(out.client_error.is_none());
    assert!(out.server_error.is_none());
    assert_eq!(out.echoed_payload.as_deref(), Some(&b"tls13-transcript-ok"[..]));
    assert!(out
        .flights
        .iter()
        .any(|r| r.direction == "C->S" && r.content_type == 0x16 && r.handshake_types == vec![0x01]));
    assert!(out
        .flights
        .iter()
        .any(|r| r.direction == "S->C" && r.content_type == 0x16 && r.handshake_types == vec![0x02]));
    assert_eq!(out.plaintext_transcript_sha256.len(), 64);
}

#[test]
fn tampered_client_finished_rejected_at_flight_3_with_bad_record_mac() {
    let out = run_transcript_experiment(TamperMode::CorruptClientFinished);
    assert_eq!(out.rejected_by, Some("Server"));
    assert_eq!(out.first_rejected_flight, Some(3));
    assert!(matches!(out.server_error, Some(Error::DecryptError)));
    assert_eq!(out.observed_alert, Some(AlertDescription::BadRecordMac));
    assert!(out.flights.iter().any(|r| r.tampered && r.flight == 3));
}

#[test]
fn tampered_server_hello_random_breaks_transcript_and_key_schedule() {
    let out = run_transcript_experiment(TamperMode::CorruptServerHelloRandom);
    assert_eq!(out.rejected_by, Some("Client"));
    assert_eq!(out.first_rejected_flight, Some(2));
    assert!(matches!(out.client_error, Some(Error::DecryptError)));
    // Server cannot decrypt the client's encrypted alert because their handshake
    // traffic keys diverged when ServerHello.random was modified.
    assert!(matches!(out.server_error, Some(Error::DecryptError)));
    assert!(out.observed_alert.is_none());
    assert!(out
        .flights
        .iter()
        .any(|r| r.tampered && r.flight == 2 && r.content_type == 0x16));
}
