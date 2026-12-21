use rayon::ThreadPoolBuilder;
use w03_day017_join_and_scope::borrow_and_scope::{
    mutate_disjoint_join, mutate_disjoint_rayon_scope, mutate_disjoint_std_scope,
    run_panic_propagation_experiment,
};

#[test]
fn rayon_scope_std_scope_and_join_produce_identical_mutations() {
    let pool = ThreadPoolBuilder::new().num_threads(4).build().unwrap();
    let base: Vec<i64> = (0..257).collect();

    let mut r_scope = base.clone();
    let mut s_scope = base.clone();
    let mut r_join = base.clone();

    mutate_disjoint_rayon_scope(&pool, &mut r_scope, 32);
    mutate_disjoint_std_scope(&mut s_scope, 32);
    mutate_disjoint_join(&pool, &mut r_join, 32);

    assert_eq!(r_scope, s_scope);
    assert_eq!(s_scope, r_join);
}

#[test]
fn panics_propagate_run_drops_and_leave_pool_healthy() {
    let pool = ThreadPoolBuilder::new().num_threads(4).build().unwrap();
    let report = run_panic_propagation_experiment(&pool);

    assert!(report.join_panicked);
    assert_eq!(report.join_drops, vec!["drop:join-left", "drop:join-right"]);
    assert_eq!(report.join_pool_recovered_sum, 42);

    assert!(report.scope_panicked);
    assert_eq!(report.scope_siblings_completed, 3);
    assert_eq!(
        report.scope_drops,
        vec!["drop:panic-task", "drop:sib-0", "drop:sib-1", "drop:sib-2"]
    );
    assert_eq!(report.scope_pool_recovered_sum, 42);
}
