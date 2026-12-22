use w06_day036_connection_state_machine::{Action, InMemoryTlsPair, Side};

#[test]
fn handshake_transitions_from_handshaking_to_ready() {
    let mut pair = InMemoryTlsPair::new("api.local").expect("init pair");
    assert!(pair.client.is_handshaking());
    assert!(pair.server.is_handshaking());

    pair.drive_handshake().expect("handshake succeeds");

    assert!(!pair.client.is_handshaking());
    assert!(!pair.server.is_handshaking());
    assert!(!pair.client.wants_write());
    assert!(!pair.server.wants_write());
    assert!(pair.c2s.is_empty());
    assert!(pair.s2c.is_empty());

    assert!(pair
        .events
        .iter()
        .any(|e| e.side == Side::Client && e.action == Action::WriteTls && e.is_handshaking));
    assert!(pair
        .events
        .iter()
        .any(|e| e.side == Side::Server && e.action == Action::ProcessNewPackets && !e.is_handshaking));
}

#[test]
fn bidirectional_exchange_and_clean_close_notify() {
    let mut pair = InMemoryTlsPair::new("service.internal").expect("init pair");
    pair.drive_handshake().expect("handshake");

    let c_msg = b"hello from manual client state machine";
    let s_got = pair
        .client_send_and_server_recv(c_msg)
        .expect("client->server");
    assert_eq!(s_got, c_msg);

    let s_msg = b"ack from manual server state machine";
    let c_got = pair
        .server_send_and_client_recv(s_msg)
        .expect("server->client");
    assert_eq!(c_got, s_msg);

    let (server_eof, client_eof) = pair.close_gracefully().expect("close_notify");
    assert_eq!(server_eof, 0, "server should read clean EOF on close_notify");
    assert_eq!(client_eof, 0, "client should read clean EOF on close_notify");

    assert!(pair
        .events
        .iter()
        .any(|e| e.side == Side::Client && e.action == Action::SendCloseNotify));
    assert!(pair
        .events
        .iter()
        .any(|e| e.side == Side::Server && e.action == Action::SendCloseNotify));
}
