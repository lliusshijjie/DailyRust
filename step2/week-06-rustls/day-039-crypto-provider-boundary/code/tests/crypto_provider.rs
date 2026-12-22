use rustls::{AlertDescription, CipherSuite, ProtocolVersion};
use w06_day039_crypto_provider_boundary::run_scenario_matrix;

#[test]
fn provider_matrix_covers_interop_key_phases_and_mismatch_alerts() {
    let results = run_scenario_matrix();
    let find = |name: &str| {
        results
            .iter()
            .find(|r| r.name == name)
            .unwrap_or_else(|| panic!("missing scenario {name}"))
    };

    for ok_name in ["ring_to_ring_default", "aws_to_aws_default", "ring_to_aws_interop"] {
        let r = find(ok_name);
        assert!(r.succeeded, "{ok_name} should succeed");
        assert_eq!(r.protocol_version, Some(ProtocolVersion::TLSv1_3));
        assert!(r.cipher_suite.is_some());
        let labels: Vec<&str> = r.client_key_phases.iter().map(|p| p.label.as_str()).collect();
        assert!(labels.contains(&"CLIENT_HANDSHAKE_TRAFFIC_SECRET"));
        assert!(labels.contains(&"SERVER_HANDSHAKE_TRAFFIC_SECRET"));
        assert!(labels.contains(&"CLIENT_TRAFFIC_SECRET_0"));
        assert!(labels.contains(&"SERVER_TRAFFIC_SECRET_0"));
    }

    let tls12 = find("aws_to_ring_tls12_ecdsa");
    assert!(tls12.succeeded);
    assert_eq!(tls12.protocol_version, Some(ProtocolVersion::TLSv1_2));
    assert_eq!(
        tls12.cipher_suite,
        Some(CipherSuite::TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256)
    );
    assert!(tls12
        .client_key_phases
        .iter()
        .any(|p| p.label == "CLIENT_RANDOM"));

    let suite_mismatch = find("suite_mismatch_tls13");
    assert!(!suite_mismatch.succeeded);
    assert_eq!(
        suite_mismatch.observed_alert,
        Some(AlertDescription::HandshakeFailure)
    );

    let ver_mismatch = find("version_mismatch_13_vs_12");
    assert!(!ver_mismatch.succeeded);
    assert_eq!(
        ver_mismatch.observed_alert,
        Some(AlertDescription::ProtocolVersion)
    );
}
