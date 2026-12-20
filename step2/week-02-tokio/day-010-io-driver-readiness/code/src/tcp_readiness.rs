use std::io;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt, Interest};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Builder;
use tokio::sync::Notify;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IoEvent {
    Registered,
    TryReadWouldBlock,
    WaitingReadable,
    ReadableWoken,
    ReadBytes(usize),
    WaitingWritable,
    WritableWoken,
    WroteBytes(usize),
    PeerClosedEof,
    Deregistered,
}

#[derive(Debug)]
pub struct ReadinessReport {
    pub payload: String,
    pub events: Vec<IoEvent>,
}

fn push(log: &Arc<Mutex<Vec<IoEvent>>>, event: IoEvent) {
    log.lock().unwrap().push(event);
}

async fn connect_pair(listener: &TcpListener) -> io::Result<(TcpStream, TcpStream)> {
    let addr = listener.local_addr()?;
    let connect_task = tokio::spawn(TcpStream::connect(addr));
    let (server, _peer) = listener.accept().await?;
    let client = connect_task.await.expect("connect task join")?;
    Ok((server, client))
}

/// 跟踪一次 loopback TCP 连接从注册（accept/connect）-> WouldBlock ->
/// `ready(READABLE)` 等待 -> 对端 `try_write` -> 唤醒读到字节 -> 对端 drop 注销 -> EOF 的完整轨迹。
pub fn run_readiness_lifecycle() -> io::Result<ReadinessReport> {
    let rt = Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()?;

    rt.block_on(async {
        let log = Arc::new(Mutex::new(Vec::<IoEvent>::new()));
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let (server, client) = connect_pair(&listener).await?;
        push(&log, IoEvent::Registered);

        // 对端尚未写入时，非阻塞 try_read 必须返回 WouldBlock。
        let mut buf = [0u8; 64];
        match server.try_read(&mut buf) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                push(&log, IoEvent::TryReadWouldBlock);
            }
            other => {
                return Err(io::Error::other(format!(
                    "expected WouldBlock before write, got {other:?}"
                )));
            }
        }

        let waiting_for_read = Arc::new(Notify::new());
        let waiting_for_read_tx = Arc::clone(&waiting_for_read);
        let read_done = Arc::new(Notify::new());
        let read_done_tx = Arc::clone(&read_done);
        let log_srv = Arc::clone(&log);

        let srv_task = tokio::spawn(async move {
            let mut read_buf = [0u8; 64];
            push(&log_srv, IoEvent::WaitingReadable);
            waiting_for_read_tx.notify_one();

            // 第一次就绪：读取数据。
            let payload = loop {
                server.ready(Interest::READABLE).await?;
                push(&log_srv, IoEvent::ReadableWoken);
                match server.try_read(&mut read_buf) {
                    Ok(n) => {
                        push(&log_srv, IoEvent::ReadBytes(n));
                        read_done_tx.notify_one();
                        break String::from_utf8_lossy(&read_buf[..n]).into_owned();
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                    Err(e) => return Err(e),
                }
            };

            // 第二次就绪：对端关闭连接 -> Ok(0) EOF。
            loop {
                server.ready(Interest::READABLE).await?;
                match server.try_read(&mut read_buf) {
                    Ok(0) => {
                        push(&log_srv, IoEvent::PeerClosedEof);
                        break;
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                    Ok(n) => return Err(io::Error::other(format!("unexpected extra {n} bytes"))),
                    Err(e) => return Err(e),
                }
            }

            Ok::<String, io::Error>(payload)
        });

        waiting_for_read.notified().await;
        // 确保服务端任务已进入 ready(READABLE) 等待。
        tokio::task::yield_now().await;

        push(&log, IoEvent::WaitingWritable);
        let msg = b"hello-io-driver";
        let mut written = 0;
        while written < msg.len() {
            client.ready(Interest::WRITABLE).await?;
            push(&log, IoEvent::WritableWoken);
            match client.try_write(&msg[written..]) {
                Ok(n) => {
                    written += n;
                    push(&log, IoEvent::WroteBytes(n));
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(e),
            }
        }

        // 等服务端读完首批数据后再 drop client，确保轨迹顺序稳定为 ReadBytes -> Deregistered -> EOF。
        read_done.notified().await;
        drop(client);
        push(&log, IoEvent::Deregistered);

        let payload = srv_task.await.expect("server task join")?;
        let events = log.lock().unwrap().clone();
        Ok(ReadinessReport { payload, events })
    })
}

/// 对比显式 `ready(READABLE|WRITABLE)` + `try_read`/`try_write` 回环 echo
/// 与高层 `AsyncReadExt`/`AsyncWriteExt`（64 KiB payload）。
pub fn run_multi_chunk_roundtrip() -> io::Result<(usize, usize)> {
    let rt = Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()?;

    rt.block_on(async {
        let total_len = 64 * 1024;
        let payload: Vec<u8> = (0..total_len).map(|i| (i % 251) as u8).collect();

        // 1. 显式 readiness API
        let raw_echo_len = echo_via_readiness(&payload).await?;
        // 2. 高层 AsyncReadExt / AsyncWriteExt
        let ext_echo_len = echo_via_async_ext(&payload).await?;

        Ok((raw_echo_len, ext_echo_len))
    })
}

async fn echo_via_readiness(payload: &[u8]) -> io::Result<usize> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let (server, client) = connect_pair(&listener).await?;
    let expected_len = payload.len();

    let echo = tokio::spawn(async move {
        let mut buf = [0u8; 4096];
        let mut echoed = 0usize;
        while echoed < expected_len {
            server.ready(Interest::READABLE).await?;
            let n = match server.try_read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(e),
            };
            let mut off = 0usize;
            while off < n {
                server.ready(Interest::WRITABLE).await?;
                match server.try_write(&buf[off..n]) {
                    Ok(w) => off += w,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                    Err(e) => return Err(e),
                }
            }
            echoed += n;
        }
        Ok::<usize, io::Error>(echoed)
    });

    let send_data = payload.to_vec();
    let writer = tokio::spawn(async move {
        let mut off = 0usize;
        while off < send_data.len() {
            client.ready(Interest::WRITABLE).await?;
            match client.try_write(&send_data[off..]) {
                Ok(w) => off += w,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(e),
            }
        }
        let mut recv = vec![0u8; send_data.len()];
        let mut got = 0usize;
        while got < send_data.len() {
            client.ready(Interest::READABLE).await?;
            match client.try_read(&mut recv[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(e),
            }
        }
        if recv != send_data {
            return Err(io::Error::other("readiness echo mismatch"));
        }
        Ok::<usize, io::Error>(got)
    });

    let srv_len = echo.await.expect("echo task")?;
    let cli_len = writer.await.expect("writer task")?;
    assert_eq!(srv_len, cli_len);
    Ok(cli_len)
}

async fn echo_via_async_ext(payload: &[u8]) -> io::Result<usize> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let (mut server, mut client) = connect_pair(&listener).await?;
    let len = payload.len();

    let echo = tokio::spawn(async move {
        let mut buf = vec![0u8; len];
        server.read_exact(&mut buf).await?;
        server.write_all(&buf).await?;
        Ok::<usize, io::Error>(buf.len())
    });

    let send_data = payload.to_vec();
    client.write_all(&send_data).await?;
    let mut recv = vec![0u8; len];
    client.read_exact(&mut recv).await?;
    if recv != send_data {
        return Err(io::Error::other("async_ext echo mismatch"));
    }
    let srv_len = echo.await.expect("ext echo task")?;
    assert_eq!(srv_len, recv.len());
    Ok(recv.len())
}
