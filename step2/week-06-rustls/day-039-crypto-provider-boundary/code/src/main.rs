use w06_day039_crypto_provider_boundary::run_scenario_matrix;

fn main() {
    for out in run_scenario_matrix() {
        let client_phases: Vec<&str> = out
            .client_key_phases
            .iter()
            .map(|p| p.label.as_str())
            .collect();
        println!(
            "{:<26} {:?}->{:?} ok={} ver={:?} suite={:?} alert={:?}",
            out.name,
            out.client_provider,
            out.server_provider,
            out.succeeded,
            out.protocol_version,
            out.cipher_suite,
            out.observed_alert
        );
        println!("  client_key_phases={client_phases:?}");
        if !out.succeeded {
            println!(
                "  client_err={:?} server_err={:?}",
                out.client_error, out.server_error
            );
        }
    }
}
