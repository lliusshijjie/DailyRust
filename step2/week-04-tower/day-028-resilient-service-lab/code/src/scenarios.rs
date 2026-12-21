use crate::metrics::{MetricsHandle, StackMetrics};
use crate::stack::{
    BackendEndpoint, StackRequest, build_buffered_p2c, build_resilient_client, build_shed_client,
    channel_discover,
};
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Builder;
use tower::load_shed::error::Overloaded;
use tower::retry::budget::TpsBudget;
use tower::timeout::error::Elapsed;
use tower::{BoxError, Service, ServiceExt};

fn paused_rt() -> tokio::runtime::Runtime {
    Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .expect("paused runtime")
}

fn classify_outcome(res: Result<&'static str, BoxError>, metrics: &MetricsHandle) {
    match res {
        Ok(_) => metrics.inc(|m| m.succeeded += 1),
        Err(e) if e.is::<Elapsed>() => metrics.inc(|m| m.timed_out += 1),
        Err(e) if e.is::<Overloaded>() => metrics.inc(|m| m.shed += 1),
        Err(_) => metrics.inc(|m| m.failed += 1),
    }
}

/// 场景 1：健康延迟偏斜（5ms vs 45ms），验证全部成功且快节点承接更多流量。
pub fn run_healthy_skew_scenario() -> StackMetrics {
    let rt = paused_rt();
    rt.block_on(async {
        let metrics = MetricsHandle::default();
        let (tx, discover) = channel_discover();
        tx.insert("fast", BackendEndpoint::new("fast", 5, 0, metrics.clone()));
        tx.insert("slow", BackendEndpoint::new("slow", 45, 0, metrics.clone()));

        let backend = build_buffered_p2c(discover, 16);
        let budget = Arc::new(TpsBudget::new(Duration::from_secs(10), 5, 0.2));
        let mut client = build_resilient_client(
            backend,
            budget,
            metrics.clone(),
            Duration::from_millis(60),
            4,
        );

        let total = 24u32;
        metrics.inc(|m| m.total_requests = total as usize);
        for id in 0..total {
            let req = StackRequest {
                id,
                idempotent: true,
            };
            let res = client.ready().await.unwrap().call(req).await;
            classify_outcome(res, &metrics);
            tokio::task::yield_now().await;
        }
        metrics.snapshot()
    })
}

/// 场景 2：瞬态错误重试恢复（每个请求首次失败，第 2 次成功）。
pub fn run_transient_retry_scenario() -> StackMetrics {
    let rt = paused_rt();
    rt.block_on(async {
        let metrics = MetricsHandle::default();
        let (tx, discover) = channel_discover();
        tx.insert("flaky", BackendEndpoint::new("flaky", 5, 1, metrics.clone()));

        let backend = build_buffered_p2c(discover, 16);
        let budget = Arc::new(TpsBudget::new(Duration::from_secs(10), 5, 0.5));
        let mut client = build_resilient_client(
            backend,
            budget,
            metrics.clone(),
            Duration::from_millis(60),
            4,
        );

        let total = 5u32;
        metrics.inc(|m| m.total_requests = total as usize);
        for id in 0..total {
            let req = StackRequest {
                id,
                idempotent: true,
            };
            let res = client.ready().await.unwrap().call(req).await;
            classify_outcome(res, &metrics);
        }
        metrics.snapshot()
    })
}

/// 场景 3：慢请求触发 60ms 超时并归还并发许可，恢复后请求仍能成功。
pub fn run_slow_timeout_scenario() -> StackMetrics {
    let rt = paused_rt();
    rt.block_on(async {
        let metrics = MetricsHandle::default();
        let (tx, discover) = channel_discover();
        let ep = BackendEndpoint::new("backend", 200, 0, metrics.clone());
        tx.insert("backend", ep.clone());

        let backend = build_buffered_p2c(discover, 16);
        let budget = Arc::new(TpsBudget::new(Duration::from_secs(10), 2, 0.1));
        let mut client = build_resilient_client(
            backend,
            budget,
            metrics.clone(),
            Duration::from_millis(60),
            2,
        );

        metrics.inc(|m| m.total_requests = 2);
        let slow_res = client
            .ready()
            .await
            .unwrap()
            .call(StackRequest {
                id: 1,
                idempotent: false,
            })
            .await;
        classify_outcome(slow_res, &metrics);

        // 后端恢复正常延迟，验证先前超时的并发许可已被释放。
        ep.set_delay_ms(5);
        let fast_res = client
            .ready()
            .await
            .unwrap()
            .call(StackRequest {
                id: 2,
                idempotent: false,
            })
            .await;
        classify_outcome(fast_res, &metrics);

        metrics.snapshot()
    })
}

/// 场景 4：端点摘除（`Change::Remove`）与过载拒绝（`LoadShed`）。
pub fn run_eviction_and_shed_scenario() -> (StackMetrics, usize) {
    let rt = paused_rt();
    rt.block_on(async {
        let metrics = MetricsHandle::default();
        let (tx, discover) = channel_discover();
        let ep_bad = BackendEndpoint::new("ep-bad", 50, 0, metrics.clone());
        let ep_good = BackendEndpoint::new("ep-good", 50, 0, metrics.clone());
        tx.insert("ep-bad", ep_bad);
        tx.insert("ep-good", ep_good.clone());

        let backend = build_buffered_p2c(discover, 16);
        let mut shed_client = build_shed_client(backend, 2);

        // 先摘除 bad 节点，确保后续流量全部落到 ep-good。
        tx.remove("ep-bad");
        ep_good.set_delay_ms(5);
        let mut after_evict_good = 0usize;
        for id in 0..4u32 {
            let who = shed_client
                .ready()
                .await
                .unwrap()
                .call(StackRequest {
                    id,
                    idempotent: false,
                })
                .await
                .unwrap();
            assert_eq!(who, "ep-good");
            after_evict_good += 1;
        }

        // 制造 50ms 并发占位：第 3 个请求触发 LoadShed -> Overloaded。
        ep_good.set_delay_ms(50);
        let f1 = shed_client.ready().await.unwrap().call(StackRequest {
            id: 10,
            idempotent: false,
        });
        let f2 = shed_client.ready().await.unwrap().call(StackRequest {
            id: 11,
            idempotent: false,
        });
        let f3 = shed_client.ready().await.unwrap().call(StackRequest {
            id: 12,
            idempotent: false,
        });
        let h1 = tokio::spawn(f1);
        let h2 = tokio::spawn(f2);
        let h3 = tokio::spawn(f3);
        let r1 = h1.await.unwrap();
        let r2 = h2.await.unwrap();
        let r3 = h3.await.unwrap();
        metrics.inc(|m| m.total_requests = 7);
        for res in [r1, r2, r3] {
            classify_outcome(res, &metrics);
        }

        (metrics.snapshot(), after_evict_good)
    })
}
