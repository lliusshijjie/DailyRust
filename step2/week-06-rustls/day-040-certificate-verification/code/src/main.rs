use w06_day040_certificate_verification::run_all_scenarios;

fn main() {
    for out in run_all_scenarios() {
        let alpn = out
            .negotiated_alpn
            .as_deref()
            .map(|b| String::from_utf8_lossy(b).into_owned());
        println!(
            "{:<16} ok={:<5} sni={:?} alpn={:?} alert={:?}",
            format!("{:?}", out.scenario),
            out.succeeded,
            out.server_sni,
            alpn,
            out.alert_description
        );
        if !out.succeeded {
            println!(
                "  client_err={:?}\n  server_err={:?}",
                out.client_error, out.server_error
            );
        }
    }
}
