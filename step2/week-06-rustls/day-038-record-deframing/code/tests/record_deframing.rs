use rustls::{AlertDescription, Error, InvalidMessage};
use w06_day038_record_deframing::{
    inject_invalid_content_type, inject_oversized_record, probe_truncated_record_buffering,
    run_chunked_session,
};

#[test]
fn chunked_1byte_and_7byte_preserve_multi_record_payload() {
    let payload: Vec<u8> = (0..20 * 1024).map(|i| ((i * 7) % 256) as u8).collect();
    let (got1, m1) = run_chunked_session(1, &payload).expect("1B chunk");
    assert_eq!(got1, payload);
    assert!(m1.tls_record_count >= 2, "20 KiB must span multiple TLS records");
    assert!(m1.partial_buffered_steps > 100);

    let (got7, m7) = run_chunked_session(7, &payload).expect("7B chunk");
    assert_eq!(got7, payload);
    assert!(m7.read_tls_calls < m1.read_tls_calls);
}

#[test]
fn oversized_record_rejected_with_decode_error_alert() {
    let res = inject_oversized_record();
    assert_eq!(res.fail_at_byte, 5, "rejected right after 5-byte TLS record header");
    assert!(matches!(
        res.receiver_error,
        Error::InvalidMessage(InvalidMessage::MessageTooLarge)
    ));
    assert_eq!(res.peer_alert, Some(AlertDescription::DecodeError));
}

#[test]
fn invalid_content_type_rejected_immediately() {
    let res = inject_invalid_content_type();
    assert_eq!(res.fail_at_byte, 1, "rejected on the very first invalid content-type byte");
    assert!(matches!(
        res.receiver_error,
        Error::InvalidMessage(InvalidMessage::InvalidContentType)
    ));
    assert_eq!(res.peer_alert, Some(AlertDescription::DecodeError));
}

#[test]
fn truncated_record_buffers_until_completed() {
    let msg = b"complete me across two reads";
    let res = probe_truncated_record_buffering(msg);
    assert_eq!(res.buffered_plaintext_before_completion, 0);
    assert_eq!(res.recovered_after_completion, msg);
}
