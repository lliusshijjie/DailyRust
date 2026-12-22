use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::rc::Rc;
use std::sync::Arc;

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
use rustls::client::{ClientConnectionData, UnbufferedClientConnection};
use rustls::crypto::ring;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::server::{ServerConnectionData, UnbufferedServerConnection};
use rustls::unbuffered::{ConnectionState, EncodeError, EncryptError, UnbufferedStatus};
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
};

trait ProcessUnbuffered {
    type Data;
    fn process<'c, 'i>(
        &'c mut self,
        incoming_tls: &'i mut [u8],
    ) -> UnbufferedStatus<'c, 'i, Self::Data>;
}

impl ProcessUnbuffered for UnbufferedClientConnection {
    type Data = ClientConnectionData;
    fn process<'c, 'i>(
        &'c mut self,
        incoming_tls: &'i mut [u8],
    ) -> UnbufferedStatus<'c, 'i, Self::Data> {
        self.process_tls_records(incoming_tls)
    }
}

impl ProcessUnbuffered for UnbufferedServerConnection {
    type Data = ServerConnectionData;
    fn process<'c, 'i>(
        &'c mut self,
        incoming_tls: &'i mut [u8],
    ) -> UnbufferedStatus<'c, 'i, Self::Data> {
        self.process_tls_records(incoming_tls)
    }
}

#[allow(deprecated)]
fn ring_provider() -> rustls::crypto::CryptoProvider {
    ring::default_provider()
}

fn build_configs(dns: &str) -> (Arc<ClientConfig>, Arc<ServerConfig>) {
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
    (Arc::new(c_cfg), Arc::new(s_cfg))
}

#[derive(Default)]
struct PipeState {
    c2s: VecDeque<u8>,
    s2c: VecDeque<u8>,
    max_io_chunk: usize,
    read_calls: usize,
    write_calls: usize,
    would_block_calls: usize,
    peak_wire_bytes: usize,
    total_wire_bytes: usize,
}

impl PipeState {
    fn record_peak(&mut self) {
        let cur = self.c2s.len().max(self.s2c.len());
        if cur > self.peak_wire_bytes {
            self.peak_wire_bytes = cur;
        }
    }
}

#[derive(Clone)]
struct PartialPipe {
    state: Rc<RefCell<PipeState>>,
    is_client: bool,
}

impl PartialPipe {
    fn pair(max_io_chunk: usize) -> (Self, Self, Rc<RefCell<PipeState>>) {
        let state = Rc::new(RefCell::new(PipeState {
            max_io_chunk,
            ..Default::default()
        }));
        (
            Self {
                state: state.clone(),
                is_client: true,
            },
            Self {
                state: state.clone(),
                is_client: false,
            },
            state,
        )
    }
}

impl Read for PartialPipe {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut st = self.state.borrow_mut();
        st.read_calls += 1;
        let max_chunk = st.max_io_chunk;
        let q = if self.is_client {
            &mut st.s2c
        } else {
            &mut st.c2s
        };
        if q.is_empty() {
            st.would_block_calls += 1;
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        let take = buf.len().min(max_chunk).min(q.len());
        for slot in &mut buf[..take] {
            *slot = q.pop_front().expect("checked len");
        }
        Ok(take)
    }
}

impl Write for PartialPipe {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut st = self.state.borrow_mut();
        st.write_calls += 1;
        let take = buf.len().min(st.max_io_chunk);
        if self.is_client {
            st.c2s.extend(&buf[..take]);
        } else {
            st.s2c.extend(&buf[..take]);
        }
        st.total_wire_bytes += take;
        st.record_peak();
        Ok(take)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct PathMetrics {
    pub path: &'static str,
    pub ownership_model: &'static str,
    pub max_io_chunk: usize,
    pub transport_read_calls: usize,
    pub transport_write_calls: usize,
    pub would_block_calls: usize,
    pub peak_wire_bytes: usize,
    pub total_wire_bytes: usize,
    pub buffer_resizes: usize,
    pub peak_caller_in_buf: usize,
    pub peak_caller_out_buf: usize,
    pub decrypted_records_in_place: usize,
    pub closed_cleanly: bool,
}

#[derive(Debug, Clone)]
pub struct ComparisonReport {
    pub payload_len: usize,
    pub stream_owned: PathMetrics,
    pub unbuffered: PathMetrics,
}

pub fn run_stream_owned(payload: &[u8], max_io_chunk: usize) -> PathMetrics {
    let dns = "stream.local";
    let (c_cfg, s_cfg) = build_configs(dns);
    let (c_pipe, s_pipe, pipe_state) = PartialPipe::pair(max_io_chunk);

    let client = ClientConnection::new(c_cfg, ServerName::try_from(dns.to_string()).expect("sni"))
        .expect("client");
    let server = ServerConnection::new(s_cfg).expect("server");
    let mut c_stream = StreamOwned::new(client, c_pipe);
    let mut s_stream = StreamOwned::new(server, s_pipe);

    let mut c_written = 0usize;
    let mut s_read = Vec::with_capacity(payload.len());
    let mut c_echo = Vec::with_capacity(payload.len());
    let mut s_echo_written = 0usize;
    let mut c_sent_close = false;
    let mut s_sent_close = false;
    let mut s_got_eof = false;
    let mut c_got_eof = false;
    let mut buf = [0u8; 512];

    for _ in 0..20_000 {
        if c_stream.conn.is_handshaking() {
            let _ = c_stream.conn.complete_io(&mut c_stream.sock);
        } else if c_written < payload.len() {
            match c_stream.write(&payload[c_written..]) {
                Ok(n) => c_written += n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => panic!("client write: {e}"),
            }
            let _ = c_stream.flush();
        } else if !c_sent_close && c_echo.len() == payload.len() {
            c_stream.conn.send_close_notify();
            let _ = c_stream.flush();
            c_sent_close = true;
        }

        if s_stream.conn.is_handshaking() {
            let _ = s_stream.conn.complete_io(&mut s_stream.sock);
        } else if !s_got_eof {
            match s_stream.read(&mut buf) {
                Ok(0) => {
                    if c_sent_close {
                        s_got_eof = true;
                    }
                }
                Ok(n) => s_read.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => panic!("server read: {e}"),
            }
        }

        if !s_stream.conn.is_handshaking() && s_read.len() == payload.len() && s_echo_written < payload.len() {
            match s_stream.write(&s_read[s_echo_written..]) {
                Ok(n) => s_echo_written += n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => panic!("server write: {e}"),
            }
            let _ = s_stream.flush();
        } else if s_got_eof && !s_sent_close {
            s_stream.conn.send_close_notify();
            let _ = s_stream.flush();
            s_sent_close = true;
        }

        if !c_stream.conn.is_handshaking() && !c_got_eof {
            match c_stream.read(&mut buf) {
                Ok(0) => {
                    if s_sent_close {
                        c_got_eof = true;
                    }
                }
                Ok(n) => c_echo.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => panic!("client read: {e}"),
            }
        }

        let _ = c_stream.flush();
        let _ = s_stream.flush();
        if s_got_eof && c_got_eof {
            break;
        }
    }

    assert_eq!(s_read, payload);
    assert_eq!(c_echo, payload);
    assert!(s_got_eof && c_got_eof);

    let st = pipe_state.borrow();
    PathMetrics {
        path: "StreamOwned",
        ownership_model: "rustls-owned internal buffers",
        max_io_chunk,
        transport_read_calls: st.read_calls,
        transport_write_calls: st.write_calls,
        would_block_calls: st.would_block_calls,
        peak_wire_bytes: st.peak_wire_bytes,
        total_wire_bytes: st.total_wire_bytes,
        buffer_resizes: 0,
        peak_caller_in_buf: 0,
        peak_caller_out_buf: 0,
        decrypted_records_in_place: 0,
        closed_cleanly: s_got_eof && c_got_eof,
    }
}

struct UnbufEndpoint<C> {
    conn: C,
    pipe: PartialPipe,
    incoming: Vec<u8>,
    in_len: usize,
    outgoing: Vec<u8>,
    out_sent: usize,
    out_len: usize,
    resizes: usize,
    peak_in: usize,
    peak_out: usize,
    in_place_records: usize,
    rx_plain: Vec<u8>,
    peer_closed: bool,
    closed: bool,
    sent_close: bool,
}

impl<C> UnbufEndpoint<C> {
    fn new(conn: C, pipe: PartialPipe, initial_cap: usize) -> Self {
        Self {
            conn,
            pipe,
            incoming: vec![0u8; initial_cap],
            in_len: 0,
            outgoing: vec![0u8; initial_cap],
            out_sent: 0,
            out_len: 0,
            resizes: 0,
            peak_in: initial_cap,
            peak_out: initial_cap,
            in_place_records: 0,
            rx_plain: Vec::new(),
            peer_closed: false,
            closed: false,
            sent_close: false,
        }
    }

    fn pull_wire(&mut self) {
        if self.in_len == self.incoming.len() {
            let new_len = (self.incoming.len() * 2).max(512);
            self.incoming.resize(new_len, 0);
            self.resizes += 1;
            self.peak_in = self.peak_in.max(self.incoming.len());
        }
        match self.pipe.read(&mut self.incoming[self.in_len..]) {
            Ok(n) => self.in_len += n,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => panic!("pull_wire: {e}"),
        }
    }

    fn push_wire(&mut self) -> bool {
        while self.out_sent < self.out_len {
            match self.pipe.write(&self.outgoing[self.out_sent..self.out_len]) {
                Ok(n) => self.out_sent += n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return false,
                Err(e) => panic!("push_wire: {e}"),
            }
        }
        self.out_sent = 0;
        self.out_len = 0;
        true
    }

    fn discard_incoming(&mut self, discard: usize) {
        if discard > 0 {
            self.incoming.copy_within(discard..self.in_len, 0);
            self.in_len -= discard;
        }
    }
}

fn push_wire_parts(
    pipe: &mut PartialPipe,
    outgoing: &[u8],
    out_sent: &mut usize,
    out_len: &mut usize,
) -> bool {
    while *out_sent < *out_len {
        match pipe.write(&outgoing[*out_sent..*out_len]) {
            Ok(n) => *out_sent += n,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return false,
            Err(e) => panic!("push_wire: {e}"),
        }
    }
    *out_sent = 0;
    *out_len = 0;
    true
}

fn step_unbuffered_endpoint<C: ProcessUnbuffered>(
    ep: &mut UnbufEndpoint<C>,
    tx_queue: &[u8],
    tx_offset: &mut usize,
    allow_close: bool,
) {
    ep.push_wire();
    ep.pull_wire();

    let UnbufferedStatus { discard, state } = ep.conn.process(&mut ep.incoming[..ep.in_len]);
    let mut need_more_in = false;

    match state.expect("unbuffered process_tls_records") {
        ConnectionState::ReadTraffic(mut traffic) => {
            while let Some(res) = traffic.next_record() {
                let rec = res.expect("decrypt record");
                ep.rx_plain.extend_from_slice(rec.payload);
                ep.in_place_records += 1;
            }
        }
        ConnectionState::ReadEarlyData(_) => {
            // 0-RTT early data is not enabled in this lab.
        }
        ConnectionState::EncodeTlsData(mut enc) => loop {
            match enc.encode(&mut ep.outgoing[ep.out_len..]) {
                Ok(n) => {
                    ep.out_len += n;
                    break;
                }
                Err(EncodeError::InsufficientSize(e)) => {
                    let req = ep.out_len + e.required_size;
                    ep.outgoing.resize(req, 0);
                    ep.resizes += 1;
                    ep.peak_out = ep.peak_out.max(req);
                }
                Err(e) => panic!("encode error: {e:?}"),
            }
        },
        ConnectionState::TransmitTlsData(tx) => {
            if push_wire_parts(&mut ep.pipe, &ep.outgoing, &mut ep.out_sent, &mut ep.out_len) {
                tx.done();
            }
        }
        ConnectionState::BlockedHandshake => {
            need_more_in = true;
        }
        ConnectionState::WriteTraffic(mut wt) => {
            if *tx_offset < tx_queue.len() {
                let chunk_end = (*tx_offset + 1024).min(tx_queue.len());
                loop {
                    match wt.encrypt(&tx_queue[*tx_offset..chunk_end], &mut ep.outgoing[ep.out_len..]) {
                        Ok(n) => {
                            ep.out_len += n;
                            *tx_offset = chunk_end;
                            break;
                        }
                        Err(EncryptError::InsufficientSize(e)) => {
                            let req = ep.out_len + e.required_size;
                            ep.outgoing.resize(req, 0);
                            ep.resizes += 1;
                            ep.peak_out = ep.peak_out.max(req);
                        }
                        Err(e) => panic!("encrypt error: {e:?}"),
                    }
                }
            } else if allow_close && !ep.sent_close {
                loop {
                    match wt.queue_close_notify(&mut ep.outgoing[ep.out_len..]) {
                        Ok(n) => {
                            ep.out_len += n;
                            ep.sent_close = true;
                            break;
                        }
                        Err(EncryptError::InsufficientSize(e)) => {
                            let req = ep.out_len + e.required_size;
                            ep.outgoing.resize(req, 0);
                            ep.resizes += 1;
                            ep.peak_out = ep.peak_out.max(req);
                        }
                        Err(e) => panic!("close_notify error: {e:?}"),
                    }
                }
            }
        }
        ConnectionState::PeerClosed => {
            ep.peer_closed = true;
        }
        ConnectionState::Closed => {
            ep.peer_closed = true;
            ep.closed = true;
        }
        _ => {}
    }

    ep.discard_incoming(discard);
    if need_more_in && ep.in_len == ep.incoming.len() {
        let next = ep.incoming.len() * 2;
        ep.incoming.resize(next, 0);
        ep.resizes += 1;
        ep.peak_in = ep.peak_in.max(next);
    }
    ep.push_wire();
}

pub fn run_unbuffered(
    payload: &[u8],
    max_io_chunk: usize,
    initial_buf_cap: usize,
) -> PathMetrics {
    let dns = "unbuf.local";
    let (c_cfg, s_cfg) = build_configs(dns);
    let (c_pipe, s_pipe, pipe_state) = PartialPipe::pair(max_io_chunk);

    let client = UnbufferedClientConnection::new(
        c_cfg,
        ServerName::try_from(dns.to_string()).expect("sni"),
    )
    .expect("unbuf client");
    let server = UnbufferedServerConnection::new(s_cfg).expect("unbuf server");

    let mut c_ep = UnbufEndpoint::new(client, c_pipe, initial_buf_cap);
    let mut s_ep = UnbufEndpoint::new(server, s_pipe, initial_buf_cap);
    let mut c_tx = 0usize;
    let mut s_tx = 0usize;

    for _ in 0..40_000 {
        let allow_c_close = c_ep.rx_plain.len() == payload.len();
        step_unbuffered_endpoint(&mut c_ep, payload, &mut c_tx, allow_c_close);

        let echo_src = s_ep.rx_plain.clone();
        let allow_s_close = s_ep.peer_closed && s_tx == payload.len();
        step_unbuffered_endpoint(&mut s_ep, &echo_src, &mut s_tx, allow_s_close);

        if c_ep.closed && s_ep.closed {
            break;
        }
    }

    assert_eq!(s_ep.rx_plain, payload);
    assert_eq!(c_ep.rx_plain, payload);
    assert!(c_ep.closed && s_ep.closed, "both endpoints must reach Closed");

    let st = pipe_state.borrow();
    PathMetrics {
        path: "Unbuffered",
        ownership_model: "caller-owned incoming/outgoing buffers",
        max_io_chunk,
        transport_read_calls: st.read_calls,
        transport_write_calls: st.write_calls,
        would_block_calls: st.would_block_calls,
        peak_wire_bytes: st.peak_wire_bytes,
        total_wire_bytes: st.total_wire_bytes,
        buffer_resizes: c_ep.resizes + s_ep.resizes,
        peak_caller_in_buf: c_ep.peak_in.max(s_ep.peak_in),
        peak_caller_out_buf: c_ep.peak_out.max(s_ep.peak_out),
        decrypted_records_in_place: c_ep.in_place_records + s_ep.in_place_records,
        closed_cleanly: c_ep.closed && s_ep.closed,
    }
}

pub fn compare_paths(
    payload: &[u8],
    max_io_chunk: usize,
    initial_unbuf_cap: usize,
) -> ComparisonReport {
    ComparisonReport {
        payload_len: payload.len(),
        stream_owned: run_stream_owned(payload, max_io_chunk),
        unbuffered: run_unbuffered(payload, max_io_chunk, initial_unbuf_cap),
    }
}
