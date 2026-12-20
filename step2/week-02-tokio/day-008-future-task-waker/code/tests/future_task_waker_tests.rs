use tokio::runtime::Builder;
use w02_day008_future_task_waker::lifecycle::{
    run_abort_trace, run_detach_on_drop_trace, run_manual_waker_trace, run_yield_once_trace,
};

fn make_rt() -> tokio::runtime::Runtime {
    Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("runtime")
}

#[test]
fn manual_waker_follows_spawn_poll_wake_ready_drop_order() {
    let rt = make_rt();
    let (output, log) = run_manual_waker_trace(&rt);
    assert_eq!(output, "done");
    assert_eq!(
        log,
        vec![
            "spawn",
            "waker_updated",
            "poll#1 -> Pending",
            "wake_trigger",
            "poll#2 -> Ready",
            "future_dropped(ready=true)",
        ]
    );
}

#[test]
fn dropping_join_handle_detaches_and_task_still_completes() {
    let rt = make_rt();
    let log = run_detach_on_drop_trace(&rt);
    let drop_idx = log.iter().position(|e| e == "join_handle_dropped").unwrap();
    let ready_idx = log.iter().position(|e| e == "poll#2 -> Ready").unwrap();
    let fut_drop_idx = log
        .iter()
        .position(|e| e == "future_dropped(ready=true)")
        .unwrap();
    assert!(drop_idx < ready_idx);
    assert!(ready_idx < fut_drop_idx);
}

#[test]
fn abort_cancels_task_and_drops_future_while_not_ready() {
    let rt = make_rt();
    let (is_cancelled, log) = run_abort_trace(&rt);
    assert!(is_cancelled);
    assert_eq!(
        log,
        vec![
            "spawn",
            "waker_updated",
            "poll#1 -> Pending",
            "abort_called",
            "future_dropped(ready=false)",
        ]
    );
}

#[test]
fn yield_once_self_wake_does_not_lose_wakeup() {
    let rt = make_rt();
    let log = run_yield_once_trace(&rt);
    assert_eq!(log, vec!["yield:poll1_wake", "yield:poll2_ready"]);
}
