use std::io::{self, Read, Write};
use std::sync::Arc;

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
use rustls::crypto::ring;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::{
    AlertDescription, ClientConfig, ClientConnection, Error, RootCertStore, ServerConfig,
    ServerConnection,
};

/// Minimal self-contained RFC 6234 SHA-256 implementation for transcript hashing.
#[derive(Clone)]
pub struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    pub fn digest(data: &[u8]) -> [u8; 32] {
        let mut h = Self::new();
        h.update(data);
        h.finalize()
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) * 8);
        while !data.is_empty() {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
    }

    pub fn finalize(mut self) -> [u8; 32] {
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&self.total_bits.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

#[derive(Debug, Clone)]
pub struct ParsedRecord {
    pub offset: usize,
    pub content_type: u8,
    pub legacy_version: u16,
    pub payload_len: usize,
    pub handshake_types: Vec<u8>,
}

pub fn parse_tls_records(wire: &[u8]) -> Vec<ParsedRecord> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos + 5 <= wire.len() {
        let content_type = wire[pos];
        let legacy_version = u16::from_be_bytes([wire[pos + 1], wire[pos + 2]]);
        let payload_len = u16::from_be_bytes([wire[pos + 3], wire[pos + 4]]) as usize;
        if pos + 5 + payload_len > wire.len() {
            break;
        }
        let payload = &wire[pos + 5..pos + 5 + payload_len];
        let mut handshake_types = Vec::new();
        if content_type == 0x16 {
            let mut hp = 0;
            while hp + 4 <= payload.len() {
                let msg_type = payload[hp];
                let msg_len =
                    ((payload[hp + 1] as usize) << 16) | ((payload[hp + 2] as usize) << 8) | payload[hp + 3] as usize;
                handshake_types.push(msg_type);
                if hp + 4 + msg_len > payload.len() {
                    break;
                }
                hp += 4 + msg_len;
            }
        }
        out.push(ParsedRecord {
            offset: pos,
            content_type,
            legacy_version,
            payload_len,
            handshake_types,
        });
        pos += 5 + payload_len;
    }
    out
}

pub fn content_type_name(ct: u8) -> &'static str {
    match ct {
        0x14 => "ChangeCipherSpec",
        0x15 => "Alert",
        0x16 => "Handshake",
        0x17 => "ApplicationData",
        _ => "Unknown",
    }
}

pub fn handshake_msg_name(mt: u8) -> &'static str {
    match mt {
        0x01 => "ClientHello",
        0x02 => "ServerHello",
        0x08 => "EncryptedExtensions",
        0x0b => "Certificate",
        0x0f => "CertificateVerify",
        0x14 => "Finished",
        _ => "Other",
    }
}

#[derive(Debug, Clone)]
pub struct WireFlightRecord {
    pub flight: usize,
    pub direction: &'static str,
    pub content_type: u8,
    pub handshake_types: Vec<u8>,
    pub payload_len: usize,
    pub record_sha256: String,
    pub transcript_sha256: String,
    pub tampered: bool,
}

#[derive(Default)]
pub struct TranscriptRecorder {
    hasher: Sha256,
    pub records: Vec<WireFlightRecord>,
}

impl TranscriptRecorder {
    pub fn observe(
        &mut self,
        flight: usize,
        direction: &'static str,
        wire: &[u8],
        tampered_content_type: Option<u8>,
    ) {
        for rec in parse_tls_records(wire) {
            let full = &wire[rec.offset..rec.offset + 5 + rec.payload_len];
            let payload = &wire[rec.offset + 5..rec.offset + 5 + rec.payload_len];
            if rec.content_type == 0x16 {
                self.hasher.update(payload);
            }
            let tampered = tampered_content_type == Some(rec.content_type);
            self.records.push(WireFlightRecord {
                flight,
                direction,
                content_type: rec.content_type,
                handshake_types: rec.handshake_types,
                payload_len: rec.payload_len,
                record_sha256: hex(&Sha256::digest(full)[..8]),
                transcript_sha256: hex(&self.hasher.clone().finalize()[..8]),
                tampered,
            });
        }
    }

    pub fn final_transcript_hex(&self) -> String {
        hex(&self.hasher.clone().finalize())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TamperMode {
    None,
    CorruptClientFinished,
    CorruptServerHelloRandom,
}

#[derive(Debug)]
pub struct TranscriptOutcome {
    pub mode: TamperMode,
    pub flights: Vec<WireFlightRecord>,
    pub plaintext_transcript_sha256: String,
    pub echoed_payload: Option<Vec<u8>>,
    pub first_rejected_flight: Option<usize>,
    pub rejected_by: Option<&'static str>,
    pub client_error: Option<Error>,
    pub server_error: Option<Error>,
    pub observed_alert: Option<AlertDescription>,
}

#[allow(deprecated)]
fn ring_provider() -> rustls::crypto::CryptoProvider {
    ring::default_provider()
}

fn build_tls13_pair(dns: &str) -> (ClientConnection, ServerConnection) {
    let mut ca_params = CertificateParams::new(Vec::new()).expect("ca params");
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca_key = KeyPair::generate().expect("ca key");
    let ca = CertifiedIssuer::self_signed(ca_params, ca_key).expect("ca cert");

    let leaf_params = CertificateParams::new(vec![dns.to_string()]).expect("leaf params");
    let leaf_key = KeyPair::generate().expect("leaf key");
    let leaf = leaf_params.signed_by(&leaf_key, &ca).expect("leaf cert");

    let mut roots = RootCertStore::empty();
    roots.add(ca.der().clone()).expect("add root");

    let c_cfg = ClientConfig::builder_with_provider(Arc::new(ring_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("tls13")
        .with_root_certificates(roots)
        .with_no_client_auth();

    let s_cfg = ServerConfig::builder_with_provider(Arc::new(ring_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("tls13")
        .with_no_client_auth()
        .with_single_cert(
            vec![leaf.der().clone()],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der())),
        )
        .expect("server cert");

    let client = ClientConnection::new(
        Arc::new(c_cfg),
        ServerName::try_from(dns.to_string()).expect("sni"),
    )
    .expect("client conn");
    let server = ServerConnection::new(Arc::new(s_cfg)).expect("server conn");
    (client, server)
}

fn extract_alert(err: &Error) -> Option<AlertDescription> {
    match err {
        Error::AlertReceived(desc) => Some(*desc),
        _ => None,
    }
}

fn drain_client(client: &mut ClientConnection) -> Vec<u8> {
    let mut out = Vec::new();
    while client.wants_write() {
        let n = client.write_tls(&mut out).expect("write_tls");
        if n == 0 {
            break;
        }
    }
    out
}

fn drain_server(server: &mut ServerConnection) -> Vec<u8> {
    let mut out = Vec::new();
    while server.wants_write() {
        let n = server.write_tls(&mut out).expect("write_tls");
        if n == 0 {
            break;
        }
    }
    out
}

fn tamper_server_hello_random(wire: &mut [u8]) -> bool {
    for rec in parse_tls_records(wire) {
        if rec.content_type == 0x16 && rec.handshake_types.first() == Some(&0x02) {
            // 5-byte record hdr + 4-byte hs hdr + 2-byte legacy version = offset 11
            let target = rec.offset + 11;
            if target < rec.offset + 5 + rec.payload_len && target < wire.len() {
                wire[target] ^= 0x01;
                return true;
            }
        }
    }
    false
}

fn tamper_client_finished(wire: &mut [u8]) -> bool {
    // In TLS 1.3 flight 3 (client -> server), Finished is sent as ApplicationData (0x17).
    for rec in parse_tls_records(wire) {
        if rec.content_type == 0x17 && rec.payload_len > 1 {
            let target = rec.offset + 5 + rec.payload_len / 2;
            wire[target] ^= 0x40;
            return true;
        }
    }
    false
}

pub fn run_transcript_experiment(mode: TamperMode) -> TranscriptOutcome {
    let (mut client, mut server) = build_tls13_pair("transcript.local");
    let mut recorder = TranscriptRecorder::default();
    let mut flight = 0usize;
    let mut client_error = None;
    let mut server_error = None;
    let mut first_rejected_flight = None;
    let mut rejected_by = None;
    let mut observed_alert = None;

    for _ in 0..16 {
        let mut c2s = drain_client(&mut client);
        if !c2s.is_empty() {
            flight += 1;
            let tampered = if mode == TamperMode::CorruptClientFinished && flight >= 3 {
                tamper_client_finished(&mut c2s).then_some(0x17)
            } else {
                None
            };
            recorder.observe(flight, "C->S", &c2s, tampered);
            let mut cur = io::Cursor::new(&c2s);
            let _ = server.read_tls(&mut cur).expect("server read_tls");
            if let Err(err) = server.process_new_packets() {
                first_rejected_flight = Some(flight);
                rejected_by = Some("Server");
                server_error = Some(err);
                // Flush server alert back to client
                let alert_wire = drain_server(&mut server);
                if !alert_wire.is_empty() {
                    flight += 1;
                    recorder.observe(flight, "S->C", &alert_wire, None);
                    let mut ac = io::Cursor::new(&alert_wire);
                    let _ = client.read_tls(&mut ac);
                    if let Err(ce) = client.process_new_packets() {
                        observed_alert = extract_alert(&ce);
                        client_error = Some(ce);
                    }
                }
                break;
            }
        }

        let mut s2c = drain_server(&mut server);
        if !s2c.is_empty() {
            flight += 1;
            let tampered = if mode == TamperMode::CorruptServerHelloRandom && flight == 2 {
                tamper_server_hello_random(&mut s2c).then_some(0x16)
            } else {
                None
            };
            recorder.observe(flight, "S->C", &s2c, tampered);
            let mut cur = io::Cursor::new(&s2c);
            let _ = client.read_tls(&mut cur).expect("client read_tls");
            if let Err(err) = client.process_new_packets() {
                first_rejected_flight = Some(flight);
                rejected_by = Some("Client");
                client_error = Some(err);
                let alert_wire = drain_client(&mut client);
                if !alert_wire.is_empty() {
                    flight += 1;
                    recorder.observe(flight, "C->S", &alert_wire, None);
                    let mut ac = io::Cursor::new(&alert_wire);
                    let _ = server.read_tls(&mut ac);
                    if let Err(se) = server.process_new_packets() {
                        observed_alert = extract_alert(&se);
                        server_error = Some(se);
                    }
                }
                break;
            }
        }

        if !client.is_handshaking()
            && !server.is_handshaking()
            && !client.wants_write()
            && !server.wants_write()
        {
            break;
        }
    }

    let echoed_payload = if client_error.is_none() && server_error.is_none() {
        let msg = b"tls13-transcript-ok";
        client.writer().write_all(msg).expect("write");
        let wire = drain_client(&mut client);
        flight += 1;
        recorder.observe(flight, "C->S", &wire, None);
        let mut cur = io::Cursor::new(&wire);
        server.read_tls(&mut cur).expect("read");
        server.process_new_packets().expect("process");
        let mut got = vec![0u8; msg.len()];
        server.reader().read_exact(&mut got).expect("read_exact");
        Some(got)
    } else {
        None
    };

    let plaintext_transcript_sha256 = recorder.final_transcript_hex();
    TranscriptOutcome {
        mode,
        flights: recorder.records,
        plaintext_transcript_sha256,
        echoed_payload,
        first_rejected_flight,
        rejected_by,
        client_error,
        server_error,
        observed_alert,
    }
}
