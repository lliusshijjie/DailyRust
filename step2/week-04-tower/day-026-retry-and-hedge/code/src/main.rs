use w04_day026_retry_and_hedge::hedge_lab::run_hedge_experiment;
use w04_day026_retry_and_hedge::retry_lab::run_retry_and_budget_experiment;

fn main() {
    let retry = run_retry_and_budget_experiment();
    println!("=== 1. Retry & TpsBudget ===");
    println!("  {retry:?}");

    let hedge = run_hedge_experiment();
    println!("\n=== 2. Hedge (idempotent vs non-idempotent) ===");
    println!("  idempotent    : {:?}", hedge.idempotent);
    println!("  non_idempotent: {:?}", hedge.non_idempotent);
}
