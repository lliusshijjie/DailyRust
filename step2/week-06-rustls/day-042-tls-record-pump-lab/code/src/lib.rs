use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::Arc;

use rustls::pki_types::ServerName;
use rustls::{AlertDescription, ClientConfig, ClientConnection, Error, ServerConfig, ServerConnection};

mod scenarios;
pub use scenarios::{ScenarioReport, run_all_scenarios};

#[derive(Debug, Clone, Copy)]
pub struct PumpLimits {
    pub max_wire_queue_bytes: usize,
    pub wire_chunk_size: usize,
    pub max_steps: usize,
}

impl Default for PumpLimits {
    fn default() -> Self {
        Self {
            max_wire_queue_bytes: 32 * 1024,
            wire_chunk_size: 16 * 1024,
            max_steps: 20_000,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct PumpStats {
    pub steps: usize,
    pub peak_c2s_bytes: usize,
    pub peak_s2c_bytes: usize,
    pub total_c2s_bytes: usize,
    pub total_s2c_bytes: usize,
    pub client_plaintext_rx: usize,
    pub server_plaintext_rx: usize,
}

impl PumpStats {
    pub fn peak_wire_bytes(&self) -> usize {
        self.peak_c2s_bytes.max(self.peak_s2c_bytes)
    }
}

#[derive(Debug)]
pub enum PumpError {
    TlsClient(Error),
    TlsServer(Error),
    BufferLimitExceeded {
        direction: &'static str,
        attempted: usize,
        limit: usize,
    },
    StepLimitExceeded,
    Io(io::Error),
}

impl std::fmt::Display for PumpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TlsClient(e) => write!(f, "client TLS error: {e}"),
            Self::TlsServer(e) => write!(f, "server TLS error: {e}"),
            Self::BufferLimitExceeded {
                direction,
                attempted,
                limit,
            } => write!(
                f,
                "buffer limit exceeded on {direction}: attempted {attempted} > limit {limit}"
            ),
            Self::StepLimitExceeded => write!(f, "pump step limit exceeded"),
            Self::Io(e) => write!(f, "io error: {e}"),
        }
    }
}

impl std::error::Error for PumpError {}

struct BoundedWriter<'a> {
    queue: &'a mut VecDeque<u8>,
    direction: &'static str,
    limit: usize,
    peak: &'a mut usize,
    total: &'a mut usize,
    overflow: Option<(usize, usize)>,
}

impl Write for BoundedWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let free = self.limit.saturating_sub(self.queue.len());
        if free == 0 {
            self.overflow = Some((self.queue.len() + buf.len(), self.limit));
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                format!("{} wire queue full (limit {})", self.direction, self.limit),
            ));
        }
        let take = buf.len().min(free);
        self.queue.extend(&buf[..take]);
        *self.peak = (*self.peak).max(self.queue.len());
        *self.total += take;
        if take < buf.len() {
            self.overflow = Some((self.queue.len() + (buf.len() - take), self.limit));
        }
        Ok(take)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub struct BoundedTlsPump {
    pub client: ClientConnection,
    pub server: ServerConnection,
    pub c2s: VecDeque<u8>,
    pub s2c: VecDeque<u8>,
    pub limits: PumpLimits,
    pub stats: PumpStats,
}

impl BoundedTlsPump {
    pub fn new(
        client_cfg: Arc<ClientConfig>,
        server_cfg: Arc<ServerConfig>,
        sni: &str,
        limits: PumpLimits,
    ) -> Self {
        let client = ClientConnection::new(
            client_cfg,
            ServerName::try_from(sni.to_string()).expect("sni"),
        )
        .expect("client");
        let server = ServerConnection::new(server_cfg).expect("server");
        Self {
            client,
            server,
            c2s: VecDeque::new(),
            s2c: VecDeque::new(),
            limits,
            stats: PumpStats::default(),
        }
    }

    pub fn flush_client(&mut self) -> Result<usize, PumpError> {
        let mut written = 0usize;
        while self.client.wants_write() {
            let mut bw = BoundedWriter {
                queue: &mut self.c2s,
                direction: "C->S",
                limit: self.limits.max_wire_queue_bytes,
                peak: &mut self.stats.peak_c2s_bytes,
                total: &mut self.stats.total_c2s_bytes,
                overflow: None,
            };
            match self.client.write_tls(&mut bw) {
                Ok(n) => {
                    written += n;
                    if let Some((attempted, limit)) = bw.overflow {
                        return Err(PumpError::BufferLimitExceeded {
                            direction: "C->S",
                            attempted,
                            limit,
                        });
                    }
                    if n == 0 {
                        break;
                    }
                }
                Err(e) => {
                    if let Some((attempted, limit)) = bw.overflow {
                        return Err(PumpError::BufferLimitExceeded {
                            direction: "C->S",
                            attempted,
                            limit,
                        });
                    }
                    return Err(PumpError::Io(e));
                }
            }
        }
        Ok(written)
    }

    pub fn flush_server(&mut self) -> Result<usize, PumpError> {
        let mut written = 0usize;
        while self.server.wants_write() {
            let mut bw = BoundedWriter {
                queue: &mut self.s2c,
                direction: "S->C",
                limit: self.limits.max_wire_queue_bytes,
                peak: &mut self.stats.peak_s2c_bytes,
                total: &mut self.stats.total_s2c_bytes,
                overflow: None,
            };
            match self.server.write_tls(&mut bw) {
                Ok(n) => {
                    written += n;
                    if let Some((attempted, limit)) = bw.overflow {
                        return Err(PumpError::BufferLimitExceeded {
                            direction: "S->C",
                            attempted,
                            limit,
                        });
                    }
                    if n == 0 {
                        break;
                    }
                }
                Err(e) => {
                    if let Some((attempted, limit)) = bw.overflow {
                        return Err(PumpError::BufferLimitExceeded {
                            direction: "S->C",
                            attempted,
                            limit,
                        });
                    }
                    return Err(PumpError::Io(e));
                }
            }
        }
        Ok(written)
    }

    fn deliver_c2s_chunk(&mut self) -> Result<usize, PumpError> {
        if self.c2s.is_empty() {
            return Ok(0);
        }
        let take = self.limits.wire_chunk_size.min(self.c2s.len());
        let chunk: Vec<u8> = self.c2s.drain(..take).collect();
        self.server
            .read_tls(&mut io::Cursor::new(&chunk))
            .map_err(PumpError::Io)?;
        self.server
            .process_new_packets()
            .map_err(PumpError::TlsServer)?;
        Ok(take)
    }

    fn deliver_s2c_chunk(&mut self) -> Result<usize, PumpError> {
        if self.s2c.is_empty() {
            return Ok(0);
        }
        let take = self.limits.wire_chunk_size.min(self.s2c.len());
        let chunk: Vec<u8> = self.s2c.drain(..take).collect();
        self.client
            .read_tls(&mut io::Cursor::new(&chunk))
            .map_err(PumpError::Io)?;
        self.client
            .process_new_packets()
            .map_err(PumpError::TlsClient)?;
        Ok(take)
    }

    pub fn drive_handshake(&mut self) -> Result<(), PumpError> {
        for _ in 0..self.limits.max_steps {
            self.stats.steps += 1;
            let mut progressed = false;
            progressed |= self.flush_client()? > 0;
            progressed |= self.deliver_c2s_chunk()? > 0;
            progressed |= self.flush_server()? > 0;
            progressed |= self.deliver_s2c_chunk()? > 0;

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
                break;
            }
        }
        Err(PumpError::StepLimitExceeded)
    }

    /// Drains any pending alert bytes from the server back to the client.
    pub fn propagate_server_alert(&mut self) -> Option<AlertDescription> {
        let _ = self.flush_server();
        while !self.s2c.is_empty() {
            if let Err(PumpError::TlsClient(Error::AlertReceived(desc))) = self.deliver_s2c_chunk()
            {
                return Some(desc);
            }
        }
        None
    }

    /// Drains any pending alert bytes from the client back to the server.
    pub fn propagate_client_alert(&mut self) -> Option<AlertDescription> {
        let _ = self.flush_client();
        while !self.c2s.is_empty() {
            if let Err(PumpError::TlsServer(Error::AlertReceived(desc))) = self.deliver_c2s_chunk()
            {
                return Some(desc);
            }
        }
        None
    }

    pub fn transfer_c2s(&mut self, payload: &[u8]) -> Result<Vec<u8>, PumpError> {
        self.client.writer().write_all(payload).map_err(PumpError::Io)?;
        let mut out = Vec::with_capacity(payload.len());
        let mut buf = [0u8; 2048];
        for _ in 0..self.limits.max_steps {
            self.stats.steps += 1;
            self.flush_client()?;
            self.deliver_c2s_chunk()?;
            self.flush_server()?;
            self.deliver_s2c_chunk()?;
            loop {
                match self.server.reader().read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        out.extend_from_slice(&buf[..n]);
                        self.stats.server_plaintext_rx += n;
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) => return Err(PumpError::Io(e)),
                }
            }
            if out.len() >= payload.len() && self.c2s.is_empty() && !self.client.wants_write() {
                return Ok(out);
            }
        }
        Err(PumpError::StepLimitExceeded)
    }

    pub fn transfer_s2c(&mut self, payload: &[u8]) -> Result<Vec<u8>, PumpError> {
        self.server.writer().write_all(payload).map_err(PumpError::Io)?;
        let mut out = Vec::with_capacity(payload.len());
        let mut buf = [0u8; 2048];
        for _ in 0..self.limits.max_steps {
            self.stats.steps += 1;
            self.flush_server()?;
            self.deliver_s2c_chunk()?;
            loop {
                match self.client.reader().read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        out.extend_from_slice(&buf[..n]);
                        self.stats.client_plaintext_rx += n;
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) => return Err(PumpError::Io(e)),
                }
            }
            if out.len() >= payload.len() && self.s2c.is_empty() && !self.server.wants_write() {
                return Ok(out);
            }
        }
        Err(PumpError::StepLimitExceeded)
    }

    pub fn close_gracefully(&mut self) -> Result<(usize, usize), PumpError> {
        self.client.send_close_notify();
        self.flush_client()?;
        while !self.c2s.is_empty() {
            self.deliver_c2s_chunk()?;
        }
        let mut tmp = [0u8; 8];
        let server_eof = self.server.reader().read(&mut tmp).map_err(PumpError::Io)?;

        self.server.send_close_notify();
        self.flush_server()?;
        while !self.s2c.is_empty() {
            self.deliver_s2c_chunk()?;
        }
        let client_eof = self.client.reader().read(&mut tmp).map_err(PumpError::Io)?;
        Ok((server_eof, client_eof))
    }
}
