use futures_core::Stream;
use std::convert::Infallible;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::sleep;
use tower::discover::Change;
use tower::{BoxError, Service};

/// 基于无界 channel 的动态服务发现源：
/// 实现 `futures_core::Stream<Item = Result<Change<K, S>, Infallible>>`，
/// 因此自动实现 `tower::discover::Discover` 且满足 `Unpin`。
pub struct ChannelDiscover<K, S> {
    rx: mpsc::UnboundedReceiver<Change<K, S>>,
}

#[derive(Clone)]
pub struct DiscoverTx<K, S> {
    tx: mpsc::UnboundedSender<Change<K, S>>,
}

impl<K, S> DiscoverTx<K, S> {
    pub fn insert(&self, key: K, svc: S) {
        let _ = self.tx.send(Change::Insert(key, svc));
    }

    pub fn remove(&self, key: K) {
        let _ = self.tx.send(Change::Remove(key));
    }
}

pub fn channel_discover<K, S>() -> (DiscoverTx<K, S>, ChannelDiscover<K, S>) {
    let (tx, rx) = mpsc::unbounded_channel();
    (DiscoverTx { tx }, ChannelDiscover { rx })
}

impl<K, S> Stream for ChannelDiscover<K, S> {
    type Item = Result<Change<K, S>, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx).map(|opt| opt.map(Ok))
    }
}

/// 可配置延迟、就绪状态与故障注入的模拟端点。
#[derive(Clone)]
pub struct MockEndpoint {
    pub name: &'static str,
    pub delay: Duration,
    pub ready: Arc<AtomicBool>,
    pub fail_calls: Arc<AtomicBool>,
    pub hits: Arc<AtomicUsize>,
}

impl MockEndpoint {
    pub fn new(name: &'static str, delay: Duration, ready: bool) -> Self {
        Self {
            name,
            delay,
            ready: Arc::new(AtomicBool::new(ready)),
            fail_calls: Arc::new(AtomicBool::new(false)),
            hits: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl Service<()> for MockEndpoint {
    type Response = &'static str;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        if self.ready.load(Ordering::Acquire) {
            Poll::Ready(Ok(()))
        } else {
            Poll::Pending
        }
    }

    fn call(&mut self, _req: ()) -> Self::Future {
        let name = self.name;
        let delay = self.delay;
        let fail = self.fail_calls.load(Ordering::Acquire);
        self.hits.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move {
            if !delay.is_zero() {
                sleep(delay).await;
            }
            if fail {
                Err(format!("endpoint {name} failed").into())
            } else {
                Ok(name)
            }
        })
    }
}
