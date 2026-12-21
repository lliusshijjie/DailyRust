use crate::discovery::{MockEndpoint, channel_discover};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::runtime::Builder;
use tower::balance::p2c::Balance;
use tower::load::{CompleteOnResponse, PeakEwmaDiscover};
use tower::{Service, ServiceExt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkewReport {
    pub fast_hits: usize,
    pub slow_hits: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsolationReport {
    pub ready_hits: usize,
    pub stuck_hits: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MembershipReport {
    pub ep_a_before: usize,
    pub ep_a_after_delta: usize,
    pub ep_b_after: usize,
}

fn paused_rt() -> tokio::runtime::Runtime {
    Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .expect("paused runtime")
}

/// 1. P2C + PeakEWMA：两个延迟悬殊端点（5ms vs 200ms），
///    逐个发出并等待 30 个请求（每轮让出一次使 `ReadyCache` 将两端点都重新提升为 ready），
///    让 P2C 真正基于 PeakEWMA 代价比较两端点并偏向快节点。
pub fn run_p2c_latency_skew() -> SkewReport {
    let rt = paused_rt();
    rt.block_on(async {
        let (tx, discover) = channel_discover();
        let fast = MockEndpoint::new("fast", Duration::from_millis(5), true);
        let slow = MockEndpoint::new("slow", Duration::from_millis(200), true);
        let fast_hits = Arc::clone(&fast.hits);
        let slow_hits = Arc::clone(&slow.hits);

        tx.insert("fast", fast);
        tx.insert("slow", slow);

        let load_discover = PeakEwmaDiscover::new(
            discover,
            Duration::from_millis(10),
            Duration::from_secs(1),
            CompleteOnResponse::default(),
        );
        let mut lb = Balance::new(load_discover);

        for _ in 0..30 {
            let _ = lb.ready().await.unwrap().call(()).await.unwrap();
            tokio::task::yield_now().await;
        }

        SkewReport {
            fast_hits: fast_hits.load(Ordering::Acquire),
            slow_hits: slow_hits.load(Ordering::Acquire),
        }
    })
}

/// 2. ReadyCache 未就绪隔离：`ep-stuck` 的 `poll_ready` 一直返回 `Pending`，
///    所有 10 个请求都必须被路由到就绪节点 `ep-ready`。
pub fn run_unready_endpoint_isolation() -> IsolationReport {
    let rt = paused_rt();
    rt.block_on(async {
        let (tx, discover) = channel_discover();
        let ep_ready = MockEndpoint::new("ep-ready", Duration::from_millis(5), true);
        let ep_stuck = MockEndpoint::new("ep-stuck", Duration::from_millis(5), false);
        let ready_hits = Arc::clone(&ep_ready.hits);
        let stuck_hits = Arc::clone(&ep_stuck.hits);

        tx.insert("ep-ready", ep_ready);
        tx.insert("ep-stuck", ep_stuck);

        let load_discover = PeakEwmaDiscover::new(
            discover,
            Duration::from_millis(10),
            Duration::from_secs(1),
            CompleteOnResponse::default(),
        );
        let mut lb = Balance::new(load_discover);

        for _ in 0..10 {
            let who = lb.ready().await.unwrap().call(()).await.unwrap();
            assert_eq!(who, "ep-ready");
        }

        IsolationReport {
            ready_hits: ready_hits.load(Ordering::Acquire),
            stuck_hits: stuck_hits.load(Ordering::Acquire),
        }
    })
}

/// 3. 动态上下线：先只有 `ep-a` 接 4 个请求；移除 `ep-a` 并加入 `ep-b` 后，
///    后续 6 个请求必须全部落到 `ep-b`。
pub fn run_dynamic_membership_change() -> MembershipReport {
    let rt = paused_rt();
    rt.block_on(async {
        let (tx, discover) = channel_discover();
        let ep_a = MockEndpoint::new("ep-a", Duration::from_millis(5), true);
        let ep_b = MockEndpoint::new("ep-b", Duration::from_millis(5), true);
        let a_hits = Arc::clone(&ep_a.hits);
        let b_hits = Arc::clone(&ep_b.hits);

        tx.insert("ep-a", ep_a);

        let load_discover = PeakEwmaDiscover::new(
            discover,
            Duration::from_millis(10),
            Duration::from_secs(1),
            CompleteOnResponse::default(),
        );
        let mut lb = Balance::new(load_discover);

        for _ in 0..4 {
            assert_eq!(lb.ready().await.unwrap().call(()).await.unwrap(), "ep-a");
        }
        let ep_a_before = a_hits.load(Ordering::Acquire);

        tx.remove("ep-a");
        tx.insert("ep-b", ep_b);

        for _ in 0..6 {
            assert_eq!(lb.ready().await.unwrap().call(()).await.unwrap(), "ep-b");
        }
        let ep_a_after_delta = a_hits.load(Ordering::Acquire) - ep_a_before;
        let ep_b_after = b_hits.load(Ordering::Acquire);

        MembershipReport {
            ep_a_before,
            ep_a_after_delta,
            ep_b_after,
        }
    })
}
