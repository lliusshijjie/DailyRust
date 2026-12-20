use w02_day010_io_driver_readiness::tcp_readiness::{
    IoEvent, run_multi_chunk_roundtrip, run_readiness_lifecycle,
};

#[test]
fn readiness_lifecycle_records_would_block_wake_read_and_eof() {
    let report = run_readiness_lifecycle().expect("readiness lifecycle");
    assert_eq!(report.payload, "hello-io-driver");

    let pos = |pred: &dyn Fn(&IoEvent) -> bool| report.events.iter().position(pred).unwrap();
    let idx_wb = pos(&|e| matches!(e, IoEvent::TryReadWouldBlock));
    let idx_wake = pos(&|e| matches!(e, IoEvent::ReadableWoken));
    let idx_read = pos(&|e| matches!(e, IoEvent::ReadBytes(15)));
    let idx_dereg = pos(&|e| matches!(e, IoEvent::Deregistered));
    let idx_eof = pos(&|e| matches!(e, IoEvent::PeerClosedEof));

    assert!(idx_wb < idx_wake);
    assert!(idx_wake < idx_read);
    assert!(idx_read < idx_dereg);
    assert!(idx_dereg < idx_eof);
}

#[test]
fn multi_chunk_roundtrip_matches_between_readiness_and_async_ext() {
    let (raw_len, ext_len) = run_multi_chunk_roundtrip().expect("roundtrip");
    assert_eq!(raw_len, 64 * 1024);
    assert_eq!(ext_len, 64 * 1024);
}
