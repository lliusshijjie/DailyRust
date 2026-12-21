use std::future::{self, Future};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use tokio::runtime::Builder;
use tower::util::BoxCloneService;
use tower::{BoxError, Layer, Service, ServiceBuilder, ServiceExt};

#[derive(Debug, Clone, Default)]
pub struct TraceLog {
    events: Arc<Mutex<Vec<String>>>,
}

impl TraceLog {
    pub fn record(&self, event: impl Into<String>) {
        self.events.lock().unwrap().push(event.into());
    }

    pub fn snapshot(&self) -> Vec<String> {
        self.events.lock().unwrap().clone()
    }
}

/// 标记层：记录构造顺序（由内向外）、请求顺序（由外向内）和响应顺序（由内向外）。
#[derive(Clone)]
pub struct TagLayer {
    name: &'static str,
    log: TraceLog,
}

impl TagLayer {
    pub fn new(name: &'static str, log: TraceLog) -> Self {
        Self { name, log }
    }
}

impl<S> Layer<S> for TagLayer {
    type Service = TagService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        self.log.record(format!("build:{}", self.name));
        TagService {
            name: self.name,
            inner,
            log: self.log.clone(),
        }
    }
}

#[derive(Clone)]
pub struct TagService<S> {
    name: &'static str,
    inner: S,
    log: TraceLog,
}

impl<S> Service<String> for TagService<S>
where
    S: Service<String, Response = String> + Send + 'static,
    S::Future: Send + 'static,
    S::Error: Send + 'static,
{
    type Response = String;
    type Error = S::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.log.record(format!("ready:{}", self.name));
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, req: String) -> Self::Future {
        let name = self.name;
        let log = self.log.clone();
        log.record(format!("req:{name}"));
        let fut = self.inner.call(format!("{name}({req})"));
        Box::pin(async move {
            let res = fut.await?;
            log.record(format!("res:{name}"));
            Ok(format!("[{name}->{res}]"))
        })
    }
}

/// 实现 `Clone` 的底层服务：clone 时主动重置 `armed = false`，
/// 说明克隆出来的服务必须重新调用 `poll_ready`。
pub struct EchoService {
    armed: bool,
    log: TraceLog,
}

impl EchoService {
    pub fn new(log: TraceLog) -> Self {
        Self { armed: false, log }
    }
}

impl Clone for EchoService {
    fn clone(&self) -> Self {
        Self {
            armed: false,
            log: self.log.clone(),
        }
    }
}

impl Service<String> for EchoService {
    type Response = String;
    type Error = BoxError;
    type Future = future::Ready<Result<Self::Response, Self::Error>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.armed = true;
        self.log.record("ready:core");
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: String) -> Self::Future {
        if !self.armed {
            return future::ready(Err("clone must call poll_ready before call".into()));
        }
        self.armed = false;
        self.log.record("core:call");
        future::ready(Ok(req))
    }
}

/// 非 `Clone` 服务：包裹在 `TagService` 内时，整个服务栈也随之失去 `Clone`。
pub struct NonCloneService;

impl Service<String> for NonCloneService {
    type Response = String;
    type Error = BoxError;
    type Future = future::Ready<Result<Self::Response, Self::Error>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: String) -> Self::Future {
        future::ready(Ok(format!("non-clone:{req}")))
    }
}

/// 验证 `ServiceBuilder` 叠加三层中间件时的构造、请求与响应顺序。
pub fn run_layer_order_experiment() -> (String, Vec<String>) {
    let rt = Builder::new_current_thread().build().expect("runtime");
    rt.block_on(async {
        let log = TraceLog::default();
        let mut svc = ServiceBuilder::new()
            .layer(TagLayer::new("L1", log.clone()))
            .layer(TagLayer::new("L2", log.clone()))
            .layer(TagLayer::new("L3", log.clone()))
            .service(EchoService::new(log.clone()));

        let res = svc.ready().await.unwrap().call("payload".to_string()).await.unwrap();
        (res, log.snapshot())
    })
}

/// 验证类型擦除（`BoxCloneService`）与 `Clone` 边界：
/// 不同层数、不同具体类型的服务栈可放入同一个 `Vec<BoxCloneService<...>>`。
pub fn run_type_erasure_and_clone_boundary() -> (Vec<String>, Result<String, BoxError>, String) {
    let rt = Builder::new_current_thread().build().expect("runtime");
    rt.block_on(async {
        let log = TraceLog::default();

        let stack_a = ServiceBuilder::new()
            .layer(TagLayer::new("A", log.clone()))
            .service(EchoService::new(log.clone()));
        let stack_b = ServiceBuilder::new()
            .layer(TagLayer::new("B1", log.clone()))
            .layer(TagLayer::new("B2", log.clone()))
            .service(EchoService::new(log.clone()));

        let services: Vec<BoxCloneService<String, String, BoxError>> =
            vec![BoxCloneService::new(stack_a), BoxCloneService::new(stack_b)];

        let mut outputs = Vec::new();
        for s in &services {
            let mut cloned = s.clone();
            outputs.push(cloned.ready().await.unwrap().call("x".to_string()).await.unwrap());
        }

        // 未重新 poll_ready 直接调用 clone 出来的 EchoService 会被拒绝。
        let mut ready_orig = EchoService::new(log.clone());
        let _ = ready_orig.ready().await.unwrap();
        let mut unready_clone = ready_orig.clone();
        let unready_clone_err = unready_clone.call("oops".to_string()).await;

        // 非 Clone 服务栈依然可用（但不实现 Clone）。
        let mut non_clone = ServiceBuilder::new()
            .layer(TagLayer::new("NC", log))
            .service(NonCloneService);
        let nc_res = non_clone.ready().await.unwrap().call("ok".to_string()).await.unwrap();

        (outputs, unready_clone_err, nc_res)
    })
}
