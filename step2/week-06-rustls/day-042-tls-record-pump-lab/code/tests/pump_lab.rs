use rustls::AlertDescription;
use w06_day042_tls_record_pump_lab::run_all_scenarios;

#[test]
fn capstone_pump_validates_all_faults_alerts_and_bounds() {
    let reports = run_all_scenarios();
    let get = |name: &str| {
        reports
            .iter()
            .find(|r| r.name == name)
            .unwrap_or_else(|| panic!("missing report {name}"))
    };

    for r in &reports {
        assert!(
            r.peak_wire_bytes <= r.limit_bytes,
            "{}: peak {} exceeded limit {}",
            r.name,
            r.peak_wire_bytes,
            r.limit_bytes
        );
    }

    assert!(get("fragmented_1byte").succeeded);
    assert!(get("close_notify_graceful").succeeded);

    assert_eq!(
        get("bad_cert_expired").mapped_alert,
        Some(AlertDescription::CertificateExpired)
    );
    assert_eq!(
        get("bad_cert_wrong_name").mapped_alert,
        Some(AlertDescription::BadCertificate)
    );
    assert_eq!(
        get("bad_cert_unknown_ca").mapped_alert,
        Some(AlertDescription::UnknownCA)
    );
    assert_eq!(
        get("oversized_record").mapped_alert,
        Some(AlertDescription::DecodeError)
    );

    let limit_case = get("wire_buffer_limit");
    assert!(!limit_case.succeeded);
    assert!(
        limit_case
            .client_error
            .as_deref()
            .unwrap_or_default()
            .contains("buffer limit exceeded")
    );
}
