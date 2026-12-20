use tokio::time::MissedTickBehavior;
use w02_day011_timers::timer_lab::{run_missed_tick_comparison, run_sleep_and_reset_experiment};

#[test]
fn sleep_reset_cancel_and_timeout_hit_exact_virtual_deadlines() {
    let report = run_sleep_and_reset_experiment();
    assert_eq!(report.initial_sleep_ms, 100);
    assert_eq!(report.reset_sleep_ms, 250);
    assert_eq!(report.cancelled_at_ms, 50);
    assert!(report.timeout_ok);
    assert_eq!(report.timeout_err_elapsed_ms, 75);
}

#[test]
fn missed_tick_behaviors_produce_expected_virtual_schedules() {
    assert_eq!(
        run_missed_tick_comparison(MissedTickBehavior::Burst),
        vec![350, 350, 350, 400, 500]
    );
    assert_eq!(
        run_missed_tick_comparison(MissedTickBehavior::Delay),
        vec![350, 450, 550, 650, 750]
    );
    assert_eq!(
        run_missed_tick_comparison(MissedTickBehavior::Skip),
        vec![350, 400, 500, 600, 700]
    );
}
