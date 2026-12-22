use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::Arc;

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
use rustls::crypto::ring;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection};

/// Ephemeral in-memory CA and leaf certificate pair (no files on disk).
pub struct EphemeralPki {
    pub ca_der: CertificateDer<'static>,
    pub leaf_der: CertificateDer<'static>,
    pub leaf_key_der: Vec<u8>,
    pub dns_name: String,
}

#[allow(deprecated)]
fn ring_provider() -> rustls::crypto::CryptoProvider {
    ring::default_provider()
}

impl EphemeralPki {
    pub fn new(dns_name: &str) -> Result<Self, rcgen::Error> {
        let mut ca_params = CertificateParams::new(Vec::new())?;
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let ca_key = KeyPair::generate()?;
        let ca = CertifiedIssuer::self_signed(ca_params, ca_key)?;

        let leaf_params = CertificateParams::new(vec![dns_name.to_string()])?;
        let leaf_key = KeyPair::generate()?;
        let leaf_cert = leaf_params.signed_by(&leaf_key, &ca)?;

        Ok(Self {
            ca_der: ca.der().clone(),
            leaf_der: leaf_cert.der().clone(),
            leaf_key_der: leaf_key.serialize_der(),
            dns_name: dns_name.to_string(),
        })
    }

    pub fn client_config(&self) -> Result<Arc<ClientConfig>, rustls::Error> {
        let mut roots = RootCertStore::empty();
        roots
            .add(self.ca_der.clone())
            .expect("ephemeral CA cert must parse");
        let cfg = ClientConfig::builder_with_provider(Arc::new(ring_provider()))
            .with_safe_default_protocol_versions()?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Arc::new(cfg))
    }

    pub fn server_config(&self) -> Result<Arc<ServerConfig>, rustls::Error> {
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.leaf_key_der.clone()));
        let cfg = ServerConfig::builder_with_provider(Arc::new(ring_provider()))
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(vec![self.leaf_der.clone()], key)?;
        Ok(Arc::new(cfg))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Client,
    Server,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    WriteTls,
    ReadTls,
    ProcessNewPackets,
    WritePlaintext,
    ReadPlaintext,
    SendCloseNotify,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateTransition {
    pub step: usize,
    pub side: Side,
    pub action: Action,
    pub bytes: usize,
    pub is_handshaking: bool,
    pub wants_read: bool,
    pub wants_write: bool,
    pub plaintext_bytes_to_read: usize,
    pub tls_bytes_to_write: usize,
}

#[derive(Debug)]
pub enum PairError {
    Rcgen(rcgen::Error),
    TlsClient(rustls::Error),
    TlsServer(rustls::Error),
    Io(io::Error),
    StepLimitExceeded,
}

impl std::fmt::Display for PairError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rcgen(e) => write!(f, "rcgen error: {e}"),
            Self::TlsClient(e) => write!(f, "client TLS error: {e}"),
            Self::TlsServer(e) => write!(f, "server TLS error: {e}"),
            Self::Io(e) => write!(f, "io error: {e}"),
            Self::StepLimitExceeded => write!(f, "handshake step limit exceeded"),
        }
    }
}

impl std::error::Error for PairError {}

impl From<rcgen::Error> for PairError {
    fn from(e: rcgen::Error) -> Self {
        Self::Rcgen(e)
    }
}

impl From<io::Error> for PairError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// In-memory client/server TLS connection pair driven manually via
/// `read_tls` / `process_new_packets` / `write_tls`.
pub struct InMemoryTlsPair {
    pub client: ClientConnection,
    pub server: ServerConnection,
    pub c2s: VecDeque<u8>,
    pub s2c: VecDeque<u8>,
    pub events: Vec<StateTransition>,
    next_step: usize,
}

impl InMemoryTlsPair {
    pub fn new(dns_name: &str) -> Result<Self, PairError> {
        let pki = EphemeralPki::new(dns_name)?;
        let client_cfg = pki.client_config().map_err(PairError::TlsClient)?;
        let server_cfg = pki.server_config().map_err(PairError::TlsServer)?;
        let server_name = ServerName::try_from(dns_name.to_string())
            .expect("valid DNS server name");

        let client =
            ClientConnection::new(client_cfg, server_name).map_err(PairError::TlsClient)?;
        let server = ServerConnection::new(server_cfg).map_err(PairError::TlsServer)?;

        Ok(Self {
            client,
            server,
            c2s: VecDeque::new(),
            s2c: VecDeque::new(),
            events: Vec::new(),
            next_step: 1,
        })
    }

    fn record(
        &mut self,
        side: Side,
        action: Action,
        bytes: usize,
        is_handshaking: bool,
        wants_read: bool,
        wants_write: bool,
        plaintext_bytes_to_read: usize,
        tls_bytes_to_write: usize,
    ) {
        let step = self.next_step;
        self.next_step += 1;
        self.events.push(StateTransition {
            step,
            side,
            action,
            bytes,
            is_handshaking,
            wants_read,
            wants_write,
            plaintext_bytes_to_read,
            tls_bytes_to_write,
        });
    }

    pub fn flush_client(&mut self) -> Result<usize, PairError> {
        let mut total = 0usize;
        while self.client.wants_write() {
            let n = self.client.write_tls(&mut self.c2s)?;
            total += n;
            let (hs, wr, ww, _, tb) = (
                self.client.is_handshaking(),
                self.client.wants_read(),
                self.client.wants_write(),
                0usize,
                0usize,
            );
            self.record(Side::Client, Action::WriteTls, n, hs, wr, ww, 0, tb);
            if n == 0 {
                break;
            }
        }
        Ok(total)
    }

    pub fn flush_server(&mut self) -> Result<usize, PairError> {
        let mut total = 0usize;
        while self.server.wants_write() {
            let n = self.server.write_tls(&mut self.s2c)?;
            total += n;
            let (hs, wr, ww) = (
                self.server.is_handshaking(),
                self.server.wants_read(),
                self.server.wants_write(),
            );
            self.record(Side::Server, Action::WriteTls, n, hs, wr, ww, 0, 0);
            if n == 0 {
                break;
            }
        }
        Ok(total)
    }

    pub fn pump_c2s(&mut self) -> Result<usize, PairError> {
        if self.c2s.is_empty() {
            return Ok(0);
        }
        let mut wire: Vec<u8> = self.c2s.drain(..).collect();
        let mut cursor = io::Cursor::new(&mut wire);
        let n = self.server.read_tls(&mut cursor)?;
        let (hs, wr, ww) = (
            self.server.is_handshaking(),
            self.server.wants_read(),
            self.server.wants_write(),
        );
        self.record(Side::Server, Action::ReadTls, n, hs, wr, ww, 0, 0);

        let state = self
            .server
            .process_new_packets()
            .map_err(PairError::TlsServer)?;
        let (hs, wr, ww) = (
            self.server.is_handshaking(),
            self.server.wants_read(),
            self.server.wants_write(),
        );
        self.record(
            Side::Server,
            Action::ProcessNewPackets,
            n,
            hs,
            wr,
            ww,
            state.plaintext_bytes_to_read(),
            state.tls_bytes_to_write(),
        );
        Ok(n)
    }

    pub fn pump_s2c(&mut self) -> Result<usize, PairError> {
        if self.s2c.is_empty() {
            return Ok(0);
        }
        let mut wire: Vec<u8> = self.s2c.drain(..).collect();
        let mut cursor = io::Cursor::new(&mut wire);
        let n = self.client.read_tls(&mut cursor)?;
        let (hs, wr, ww) = (
            self.client.is_handshaking(),
            self.client.wants_read(),
            self.client.wants_write(),
        );
        self.record(Side::Client, Action::ReadTls, n, hs, wr, ww, 0, 0);

        let state = self
            .client
            .process_new_packets()
            .map_err(PairError::TlsClient)?;
        let (hs, wr, ww) = (
            self.client.is_handshaking(),
            self.client.wants_read(),
            self.client.wants_write(),
        );
        self.record(
            Side::Client,
            Action::ProcessNewPackets,
            n,
            hs,
            wr,
            ww,
            state.plaintext_bytes_to_read(),
            state.tls_bytes_to_write(),
        );
        Ok(n)
    }

    /// Drives the handshake until neither side is handshaking and no TLS bytes remain pending.
    pub fn drive_handshake(&mut self) -> Result<(), PairError> {
        for _ in 0..64 {
            let mut progressed = false;
            progressed |= self.flush_client()? > 0;
            progressed |= self.pump_c2s()? > 0;
            progressed |= self.flush_server()? > 0;
            progressed |= self.pump_s2c()? > 0;

            let done = !self.client.is_handshaking()
                && !self.server.is_handshaking()
                && !self.client.wants_write()
                && !self.server.wants_write()
                && self.c2s.is_empty()
                && self.s2c.is_empty();
            if done {
                return Ok(());
            }
            if !progressed {
                return Err(PairError::StepLimitExceeded);
            }
        }
        Err(PairError::StepLimitExceeded)
    }

    pub fn client_send_and_server_recv(&mut self, msg: &[u8]) -> Result<Vec<u8>, PairError> {
        self.client.writer().write_all(msg)?;
        let (hs, wr, ww) = (
            self.client.is_handshaking(),
            self.client.wants_read(),
            self.client.wants_write(),
        );
        self.record(Side::Client, Action::WritePlaintext, msg.len(), hs, wr, ww, 0, 0);

        self.flush_client()?;
        self.pump_c2s()?;
        // Flush any post-handshake server messages (e.g. TLS 1.3 NewSessionTicket)
        self.flush_server()?;
        self.pump_s2c()?;

        let mut received = vec![0u8; msg.len()];
        self.server.reader().read_exact(&mut received)?;
        let (hs, wr, ww) = (
            self.server.is_handshaking(),
            self.server.wants_read(),
            self.server.wants_write(),
        );
        self.record(
            Side::Server,
            Action::ReadPlaintext,
            received.len(),
            hs,
            wr,
            ww,
            0,
            0,
        );
        Ok(received)
    }

    pub fn server_send_and_client_recv(&mut self, msg: &[u8]) -> Result<Vec<u8>, PairError> {
        self.server.writer().write_all(msg)?;
        let (hs, wr, ww) = (
            self.server.is_handshaking(),
            self.server.wants_read(),
            self.server.wants_write(),
        );
        self.record(Side::Server, Action::WritePlaintext, msg.len(), hs, wr, ww, 0, 0);

        self.flush_server()?;
        self.pump_s2c()?;

        let mut received = vec![0u8; msg.len()];
        self.client.reader().read_exact(&mut received)?;
        let (hs, wr, ww) = (
            self.client.is_handshaking(),
            self.client.wants_read(),
            self.client.wants_write(),
        );
        self.record(
            Side::Client,
            Action::ReadPlaintext,
            received.len(),
            hs,
            wr,
            ww,
            0,
            0,
        );
        Ok(received)
    }

    /// Performs mutual graceful shutdown via `close_notify` and verifies clean `Ok(0)` EOF.
    pub fn close_gracefully(&mut self) -> Result<(usize, usize), PairError> {
        self.client.send_close_notify();
        self.record(
            Side::Client,
            Action::SendCloseNotify,
            0,
            self.client.is_handshaking(),
            self.client.wants_read(),
            self.client.wants_write(),
            0,
            0,
        );
        self.flush_client()?;
        self.pump_c2s()?;

        let mut eof_buf = [0u8; 8];
        let server_eof = self.server.reader().read(&mut eof_buf)?;

        self.server.send_close_notify();
        self.record(
            Side::Server,
            Action::SendCloseNotify,
            0,
            self.server.is_handshaking(),
            self.server.wants_read(),
            self.server.wants_write(),
            0,
            0,
        );
        self.flush_server()?;
        self.pump_s2c()?;

        let client_eof = self.client.reader().read(&mut eof_buf)?;
        Ok((server_eof, client_eof))
    }
}
