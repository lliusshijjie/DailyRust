use std::time::Duration;
use w02_day014_mini_runtime_lab::compare::run_all_comparisons;
use w02_day014_mini_runtime_lab::runtime::MiniRuntime;
use w02_day014_mini_runtime_lab::task::MiniJoinError;

#[test]
fn mini_runtime_matches_tokio_across_all_five_scenarios() {
    let rows = run_all_comparisons();
    assert_eq!(rows.len(), 5);
    for row in rows {
        assert!(
            row.matched,
            "scenario '{}' diverged: mini='{}' vs tokio='{}'",
            row.scenario, row.mini_result, row.tokio_result
        );
    }
}

#[test]
fn mini_runtime_records_stats_and_isolates_abort_and_panic() {
    let rt = MiniRuntime::new();
    let (ok, cancelled, panicked) = rt.block_on(async {
        let s = rt.sleep(Duration::from_millis(5));
        let h_ok = rt.spawn(async move {
            s.await;
            99
        });
        let h_abort = rt.spawn(std::future::pending::<()>());
        h_abort.abort();
        let h_panic = rt.spawn(async {
            panic!("intentional test panic");
        });
        (h_ok.await, h_abort.await, h_panic.await)
    });

    assert_eq!(ok, Ok(99));
    assert_eq!(cancelled, Err(MiniJoinError::Cancelled));
    assert_eq!(panicked, Err(MiniJoinError::Panicked));

    let stats = rt.stats();
    assert!(stats.polls >= 3);
    assert!(stats.timers_fired >= 1);
    assert_eq!(stats.aborted, 1);
    assert_eq!(stats.panicked, 1);
}
