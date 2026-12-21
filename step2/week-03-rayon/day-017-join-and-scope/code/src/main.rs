use rayon::ThreadPoolBuilder;
use w03_day017_join_and_scope::borrow_and_scope::{
    mutate_disjoint_join, mutate_disjoint_rayon_scope, mutate_disjoint_std_scope,
    run_panic_propagation_experiment,
};

fn main() {
    let pool = ThreadPoolBuilder::new().num_threads(4).build().unwrap();
    let base: Vec<i64> = (0..32).collect();

    let mut a = base.clone();
    let mut b = base.clone();
    let mut c = base.clone();
    mutate_disjoint_rayon_scope(&pool, &mut a, 8);
    mutate_disjoint_std_scope(&mut b, 8);
    mutate_disjoint_join(&pool, &mut c, 8);
    assert_eq!(a, b);
    assert_eq!(b, c);
    println!("=== disjoint mutable slice outputs match ===");
    println!("  first 8: {:?}", &a[..8]);

    let p = run_panic_propagation_experiment(&pool);
    println!("\n=== panic propagation ===");
    println!(
        "  join : panicked={} drops={:?} recovered={}",
        p.join_panicked, p.join_drops, p.join_pool_recovered_sum
    );
    println!(
        "  scope: panicked={} siblings={} drops={:?} recovered={}",
        p.scope_panicked, p.scope_siblings_completed, p.scope_drops, p.scope_pool_recovered_sum
    );
}
