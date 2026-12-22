use w05_day032_commit_crash_safety::crash_lab::{CrashState, run_commit_crash_experiment};

#[test]
fn every_commit_cut_point_recovers_only_old_or_new_consistent_state() {
    for two_phase in [false, true] {
        let results = run_commit_crash_experiment(two_phase);
        assert!(!results.is_empty());

        for r in &results {
            assert!(r.integrity_ok, "integrity failed at {r:?}");
            assert!(
                matches!(r.state, CrashState::OldConsistent | CrashState::NewConsistent),
                "inconsistent state at {r:?}"
            );
        }

        assert_eq!(results.first().unwrap().state, CrashState::OldConsistent);
        assert_eq!(results.last().unwrap().state, CrashState::NewConsistent);
    }
}
