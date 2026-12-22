use w06_day042_tls_record_pump_lab::run_all_scenarios;

fn main() {
    println!(
        "{:<24} {:<6} {:<24} {:>10} / {:<6} {}",
        "scenario", "ok", "mapped_alert", "peak_B", "limit", "notes"
    );
    for r in run_all_scenarios() {
        let alert = r
            .mapped_alert
            .map(|a| format!("{a:?}"))
            .unwrap_or_else(|| "-".to_string());
        println!(
            "{:<24} {:<6} {:<24} {:>10} / {:<6} {}",
            r.name, r.succeeded, alert, r.peak_wire_bytes, r.limit_bytes, r.notes
        );
        if let Some(e) = &r.client_error {
            println!("  client_err: {e}");
        }
        if let Some(e) = &r.server_error {
            println!("  server_err: {e}");
        }
    }
}
