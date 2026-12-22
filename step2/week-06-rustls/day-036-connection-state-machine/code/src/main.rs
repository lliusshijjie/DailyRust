use w06_day036_connection_state_machine::InMemoryTlsPair;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut pair = InMemoryTlsPair::new("localhost")?;
    pair.drive_handshake()?;

    let req = b"GET /state-machine HTTP/1.1\r\nHost: localhost\r\n\r\n";
    let srv_got = pair.client_send_and_server_recv(req)?;
    assert_eq!(srv_got, req);

    let resp = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
    let cli_got = pair.server_send_and_client_recv(resp)?;
    assert_eq!(cli_got, resp);

    let (server_eof, client_eof) = pair.close_gracefully()?;
    println!(
        "Negotiated {:?} / {:?}",
        pair.client.protocol_version(),
        pair.client.negotiated_cipher_suite().map(|s| s.suite())
    );
    println!("Graceful EOF reads: server={server_eof}, client={client_eof}");
    println!(
        "{:>4} {:<6} {:<18} {:>6} {:<6} {:<6} {:<6} {:>6} {:>6}",
        "step", "side", "action", "bytes", "hs", "w_rd", "w_wr", "pt_rd", "tls_wr"
    );
    for ev in &pair.events {
        println!(
            "{:>4} {:<6?} {:<18?} {:>6} {:<6} {:<6} {:<6} {:>6} {:>6}",
            ev.step,
            ev.side,
            ev.action,
            ev.bytes,
            ev.is_handshaking,
            ev.wants_read,
            ev.wants_write,
            ev.plaintext_bytes_to_read,
            ev.tls_bytes_to_write
        );
    }
    Ok(())
}
