use std::time::Duration;
use tokio::runtime::Builder;
use tokio::time::{Instant, MissedTickBehavior, advance, interval, sleep, timeout};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SleepReport {
    pub initial_sleep_ms: u64,
    pub reset_sleep_ms: u64,
    pub cancelled_at_ms: u64,
    pub timeout_ok: bool,
    pub timeout_err_elapsed_ms: u64,
}

fn paused_rt() -> tokio::runtime::Runtime {
    Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .expect("build paused timer runtime")
}

/// 在暂停的虚拟时钟下验证 `sleep`、`Sleep::reset`、竞争取消和 `timeout` 截止时间。
pub fn run_sleep_and_reset_experiment() -> SleepReport {
    let rt = paused_rt();
    rt.block_on(async {
        // 1. 普通 sleep(100ms)
        let t0 = Instant::now();
        sleep(Duration::from_millis(100)).await;
        let initial_sleep_ms = t0.elapsed().as_millis() as u64;

        // 2. Pin + Sleep::reset 原地复用同一个定时器槽位，延长截止时间到 t1 + 250ms
        let t1 = Instant::now();
        let s = sleep(Duration::from_millis(100));
        tokio::pin!(s);
        s.as_mut().reset(t1 + Duration::from_millis(250));
        s.await;
        let reset_sleep_ms = t1.elapsed().as_millis() as u64;

        // 3. 取消：50ms 获胜时 500ms 定时器被 drop 并从时间轮摘除
        let t2 = Instant::now();
        let winner = tokio::select! {
            _ = sleep(Duration::from_millis(50)) => "short",
            _ = sleep(Duration::from_millis(500)) => "long",
        };
        assert_eq!(winner, "short");
        let cancelled_at_ms = t2.elapsed().as_millis() as u64;

        // 4. timeout 成功 vs 超时边界
        let ok_res = timeout(Duration::from_millis(100), async {
            sleep(Duration::from_millis(20)).await;
            42
        })
        .await;
        let timeout_ok = ok_res == Ok(42);

        let t3 = Instant::now();
        let err_res = timeout(
            Duration::from_millis(75),
            sleep(Duration::from_millis(300)),
        )
        .await;
        assert!(err_res.is_err());
        let timeout_err_elapsed_ms = t3.elapsed().as_millis() as u64;

        SleepReport {
            initial_sleep_ms,
            reset_sleep_ms,
            cancelled_at_ms,
            timeout_ok,
            timeout_err_elapsed_ms,
        }
    })
}

/// 在暂停的虚拟时钟下比较三种 `MissedTickBehavior`：
/// - 在 t=0ms 消费第 0 次 tick
/// - 通过 `advance(350ms)` 模拟消费者停顿 350ms（错过 100/200/300 三个 tick）
/// - 连续记录接下来 5 次 `tick().await` 的虚拟耗时（毫秒）
pub fn run_missed_tick_comparison(behavior: MissedTickBehavior) -> Vec<u64> {
    let rt = paused_rt();
    rt.block_on(async {
        let start = Instant::now();
        let mut ticker = interval(Duration::from_millis(100));
        ticker.set_missed_tick_behavior(behavior);

        // 首次 tick 立即在 t=0ms 完成。
        ticker.tick().await;
        // 模拟消费者卡顿 350ms。
        advance(Duration::from_millis(350)).await;

        let mut timestamps = Vec::with_capacity(5);
        for _ in 0..5 {
            ticker.tick().await;
            timestamps.push(start.elapsed().as_millis() as u64);
        }
        timestamps
    })
}
