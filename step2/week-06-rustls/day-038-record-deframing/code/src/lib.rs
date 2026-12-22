use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::Arc;

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
use rustls::crypto::ring;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::{
    AlertDescription, ClientConfig, ClientConnection, Error, RootCertStore, ServerConfig,
    ServerConnection,
};

#[allow(deprecated)]
fn ring_provider() -> rustls::crypto::CryptoProvider {
    ring::default_provider()
}

fn build_pair(dns: &str) -> (ClientConnection, ServerConnection) {
    let mut ca_params = CertificateParams::new(Vec::new()).expect("ca params");
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca_key = KeyPair::generate().expect("ca key");
    let ca = CertifiedIssuer::self_signed(ca_params, ca_key).expect("ca cert");

    let leaf_params = CertificateParams::new(vec![dns.to_string()]).expect("leaf params");
    let leaf_key = KeyPair::generate().expect("leaf key");
    let leaf = leaf_params.signed_by(&leaf_key, &ca).expect("leaf cert");

    let mut roots = RootCertStore::empty();
    roots.add(ca.der().clone()).expect("root");

    let c_cfg = ClientConfig::builder_with_provider(Arc::new(ring_provider()))
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    let s_cfg = ServerConfig::builder_with_provider(Arc::new(ring_provider()))
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_no_client_auth()
        .with_single_cert(
            vec![leaf.der().clone()],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der())),
        )
        .expect("cert");

    let client = ClientConnection::new(
        Arc::new(c_cfg),
        ServerName::try_from(dns.to_string()).expect("sni"),
    )
    .expect("client");
    let server = ServerConnection::new(Arc::new(s_cfg)).expect("server");
    (client, server)
}

#[derive(Debug, Clone)]
pub struct DeframingMetrics {
    pub chunk_size: usize,
    pub read_tls_calls: usize,
    pub process_calls: usize,
    pub partial_buffered_steps: usize,
    pub plaintext_deliveries: usize,
    pub total_wire_bytes: usize,
    pub tls_record_count: usize,
}

fn count_tls_records(wire: &[u8]) -> usize {
    let mut pos = 0;
    let mut count = 0;
    while pos + 5 <= wire.len() {
        let len = u16::from_be_bytes([wire[pos + 3], wire[pos + 4]]) as usize;
        if pos + 5 + len > wire.len() {
            break;
        }
        count += 1;
        pos += 5 + len;
    }
    count
}

fn drain_to_queue<D: rustls::SideData>(
    src: &mut rustls::ConnectionCommon<D>,
    q: &mut VecDeque<u8>,
    metrics: &mut DeframingMetrics,
) {
    let mut tmp = Vec::new();
    while src.wants_write() {
        let n = src.write_tls(&mut tmp).expect("write_tls");
        if n == 0 {
            break;
        }
    }
    if !tmp.is_empty() {
        metrics.tls_record_count += count_tls_records(&tmp);
        metrics.total_wire_bytes += tmp.len();
        q.extend(tmp);
    }
}

fn feed_chunk<D: rustls::SideData>(
    dst: &mut rustls::ConnectionCommon<D>,
    q: &mut VecDeque<u8>,
    chunk_size: usize,
    metrics: &mut DeframingMetrics,
) -> Result<usize, Error> {
    if q.is_empty() {
        return Ok(0);
    }
    let slice = q.make_contiguous();
    let take = chunk_size.min(slice.len());
    let mut cur = io::Cursor::new(&slice[..take]);
    let n = dst.read_tls(&mut cur).expect("read_tls");
    if n > 0 {
        q.drain(..n);
    }
    metrics.read_tls_calls += 1;
    let state = dst.process_new_packets()?;
    metrics.process_calls += 1;
    if state.plaintext_bytes_to_read() == 0 {
        metrics.partial_buffered_steps += 1;
    } else {
        metrics.plaintext_deliveries += 1;
    }
    Ok(n)
}

/// Drives a complete handshake + multi-record payload transfer feeding at most `chunk_size`
/// bytes per `read_tls` call.
pub fn run_chunked_session(
    chunk_size: usize,
    payload: &[u8],
) -> Result<(Vec<u8>, DeframingMetrics), Error> {
    assert!(chunk_size > 0);
    let (mut client, mut server) = build_pair("deframe.local");
    let mut c2s = VecDeque::new();
    let mut s2c = VecDeque::new();
    let mut metrics = DeframingMetrics {
        chunk_size,
        read_tls_calls: 0,
        process_calls: 0,
        partial_buffered_steps: 0,
        plaintext_deliveries: 0,
        total_wire_bytes: 0,
        tls_record_count: 0,
    };

    // Handshake with bounded chunks
    loop {
        drain_to_queue(&mut client, &mut c2s, &mut metrics);
        let moved_c = feed_chunk(&mut server, &mut c2s, chunk_size, &mut metrics)?;
        drain_to_queue(&mut server, &mut s2c, &mut metrics);
        let moved_s = feed_chunk(&mut client, &mut s2c, chunk_size, &mut metrics)?;
        if !client.is_handshaking()
            && !server.is_handshaking()
            && c2s.is_empty()
            && s2c.is_empty()
            && !client.wants_write()
            && !server.wants_write()
        {
            break;
        }
        if moved_c == 0 && moved_s == 0 && !client.wants_write() && !server.wants_write() {
            break;
        }
    }

    client.writer().write_all(payload).expect("write payload");
    let mut recovered = Vec::with_capacity(payload.len());
    let mut buf = [0u8; 4096];

    loop {
        drain_to_queue(&mut client, &mut c2s, &mut metrics);
        let moved_c = feed_chunk(&mut server, &mut c2s, chunk_size, &mut metrics)?;
        drain_to_queue(&mut server, &mut s2c, &mut metrics);
        let _ = feed_chunk(&mut client, &mut s2c, chunk_size, &mut metrics)?;

        loop {
            match server.reader().read(&mut buf) {
                Ok(0) => break,
                Ok(n) => recovered.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => panic!("unexpected read error: {e}"),
            }
        }

        if recovered.len() >= payload.len() && c2s.is_empty() && !client.wants_write() {
            break;
        }
        if moved_c == 0 && !client.wants_write() {
            break;
        }
    }

    Ok((recovered, metrics))
}

fn established_pair() -> (ClientConnection, ServerConnection) {
    let (mut client, mut server) = build_pair("deframe.local");
    let mut buf = Vec::new();
    while client.is_handshaking() || server.is_handshaking() || client.wants_write() || server.wants_write() {
        buf.clear();
        while client.wants_write() {
            let n = client.write_tls(&mut buf).expect("c write");
            if n == 0 {
                break;
            }
        }
        if !buf.is_empty() {
            server.read_tls(&mut io::Cursor::new(&buf)).expect("s read");
            server.process_new_packets().expect("s proc");
        }
        buf.clear();
        while server.wants_write() {
            let n = server.write_tls(&mut buf).expect("s write");
            if n == 0 {
                break;
            }
        }
        if !buf.is_empty() {
            client.read_tls(&mut io::Cursor::new(&buf)).expect("c read");
            client.process_new_packets().expect("c proc");
        }
    }
    (client, server)
}

#[derive(Debug)]
pub struct FaultProbeResult {
    pub fail_at_byte: usize,
    pub receiver_error: Error,
    pub peer_alert: Option<AlertDescription>,
}

fn feed_fault_byte_by_byte(crafted: &[u8]) -> FaultProbeResult {
    let (mut client, mut server) = established_pair();
    for (idx, &byte) in crafted.iter().enumerate() {
        let one = [byte];
        server.read_tls(&mut io::Cursor::new(&one)).expect("read 1B");
        if let Err(err) = server.process_new_packets() {
            let mut alert_wire = Vec::new();
            while server.wants_write() {
                let n = server.write_tls(&mut alert_wire).expect("write alert");
                if n == 0 {
                    break;
                }
            }
            let peer_alert = if !alert_wire.is_empty() {
                client
                    .read_tls(&mut io::Cursor::new(&alert_wire))
                    .expect("client read alert");
                match client.process_new_packets() {
                    Err(Error::AlertReceived(desc)) => Some(desc),
                    _ => None,
                }
            } else {
                None
            };
            return FaultProbeResult {
                fail_at_byte: idx + 1,
                receiver_error: err,
                peer_alert,
            };
        }
    }
    panic!("expected crafted record to be rejected");
}

pub fn inject_oversized_record() -> FaultProbeResult {
    // 0x4801 = 18433 bytes (> 16384 + 2048 TLS record max)
    let mut crafted = vec![0x17, 0x03, 0x03, 0x48, 0x01];
    crafted.extend_from_slice(&[0xAA; 16]);
    feed_fault_byte_by_byte(&crafted)
}

pub fn inject_invalid_content_type() -> FaultProbeResult {
    let crafted = [0xFF, 0x03, 0x03, 0x00, 0x05, 1, 2, 3, 4, 5];
    feed_fault_byte_by_byte(&crafted)
}

#[derive(Debug)]
pub struct TruncationProbe {
    pub record_len: usize,
    pub split_at: usize,
    pub buffered_plaintext_before_completion: usize,
    pub recovered_after_completion: Vec<u8>,
}

pub fn probe_truncated_record_buffering(msg: &[u8]) -> TruncationProbe {
    let (mut client, mut server) = established_pair();
    client.writer().write_all(msg).expect("write");
    let mut wire = Vec::new();
    while client.wants_write() {
        let n = client.write_tls(&mut wire).expect("write_tls");
        if n == 0 {
            break;
        }
    }
    assert!(wire.len() > 10);
    let split_at = wire.len() / 2;
    server
        .read_tls(&mut io::Cursor::new(&wire[..split_at]))
        .expect("read prefix");
    let state_before = server
        .process_new_packets()
        .expect("partial record must stay buffered");
    let buffered_plaintext_before_completion = state_before.plaintext_bytes_to_read();

    server
        .read_tls(&mut io::Cursor::new(&wire[split_at..]))
        .expect("read suffix");
    server
        .process_new_packets()
        .expect("completed record decrypts");
    let mut recovered = vec![0u8; msg.len()];
    server.reader().read_exact(&mut recovered).expect("read_exact");

    TruncationProbe {
        record_len: wire.len(),
        split_at,
        buffered_plaintext_before_completion,
        recovered_after_completion: recovered,
    }
}
