use std::sync::Arc;
use tokio::runtime::Builder;
use tokio::sync::{Notify, mpsc};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CancelSafetyReport {
    pub sent: Vec<u32>,
    pub unsafe_received: Vec<u32>,
    pub unsafe_dropped_item: Option<u32>,
    pub safe_received: Vec<u32>,
}

/// 取消不安全示例：在同一个 `async fn` 里先 `rx.recv().await` 取出消息，
/// 再等待另一个永不就绪的 `gate.notified().await`。一旦外层 `select!` 取消该分支，
/// 已经取出的消息会随局部栈帧被丢弃，无法回到 channel。
async fn pop_then_wait_unsafe(
    rx: &mut mpsc::Receiver<u32>,
    gate: &Notify,
    popped_tx: tokio::sync::oneshot::Sender<u32>,
) -> Option<u32> {
    let item = rx.recv().await?;
    let _ = popped_tx.send(item);
    gate.notified().await;
    Some(item)
}

/// 对照 cancel-unsafe 与 cancel-safe 两种 `tokio::select!` 写法。
pub fn run_cancel_unsafe_vs_safe_select() -> CancelSafetyReport {
    let rt = Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("build runtime");

    rt.block_on(async {
        let sent = vec![1, 2, 3];

        // --- A. Cancel-unsafe ---
        let (tx_u, mut rx_u) = mpsc::channel::<u32>(8);
        for &v in &sent {
            tx_u.send(v).await.unwrap();
        }
        drop(tx_u);

        let never_gate = Arc::new(Notify::new());
        let cancel_now = Arc::new(Notify::new());
        let (popped_tx, popped_rx) = tokio::sync::oneshot::channel();
        let cancel_c = Arc::clone(&cancel_now);
        tokio::spawn(async move {
            let item = popped_rx.await.ok();
            if item.is_some() {
                cancel_c.notify_one();
            }
        });

        let mut unsafe_received = Vec::new();
        let lost_in_select = tokio::select! {
            res = pop_then_wait_unsafe(&mut rx_u, &never_gate, popped_tx) => res,
            _ = cancel_now.notified() => None,
        };
        if let Some(v) = lost_in_select {
            unsafe_received.push(v);
        }
        while let Some(v) = rx_u.recv().await {
            unsafe_received.push(v);
        }
        let unsafe_dropped_item = sent
            .iter()
            .copied()
            .find(|v| !unsafe_received.contains(v));

        // --- B. Cancel-safe：只把 `rx.recv()` 放进 `select!`，
        // 取出后放在外层状态 `pending: Option<u32>` 里保存 ---
        let (tx_s, mut rx_s) = mpsc::channel::<u32>(8);
        for &v in &sent {
            tx_s.send(v).await.unwrap();
        }
        drop(tx_s);

        let mut safe_received = Vec::new();
        let mut pending: Option<u32> = None;
        let mut ticks = 0usize;
        let tick_notify = Arc::new(Notify::new());

        loop {
            if let Some(item) = pending.take() {
                safe_received.push(item);
                continue;
            }
            if ticks < 3 {
                // 连续制造 3 次取消分支竞争，模拟周期性控制消息打断 recv。
                ticks += 1;
                tick_notify.notify_one();
            }
            tokio::select! {
                biased;
                _ = tick_notify.notified(), if ticks <= 3 && safe_received.len() < sent.len() => {
                    // 控制分支获胜不会丢失 channel 里尚未 pop 的消息。
                }
                maybe_item = rx_s.recv() => match maybe_item {
                    Some(v) => pending = Some(v),
                    None => break,
                }
            }
        }

        CancelSafetyReport {
            sent,
            unsafe_received,
            unsafe_dropped_item,
            safe_received,
        }
    })
}
