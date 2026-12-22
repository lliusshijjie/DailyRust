use rustls::{AlertDescription, CertificateError, Error};
use w06_day040_certificate_verification::{CertScenario, run_cert_scenario};

#[test]
fn valid_cert_negotiates_sni_and_alpn() {
    let out = run_cert_scenario(CertScenario::ValidWithAlpn);
    assert!(out.succeeded);
    assert_eq!(out.server_sni.as_deref(), Some("api.service.example"));
    assert_eq!(out.negotiated_alpn.as_deref(), Some(&b"h2"[..]));
    assert!(out.alert_description.is_none());
}

#[test]
fn expired_cert_maps_to_certificate_expired_alert() {
    let out = run_cert_scenario(CertScenario::ExpiredCert);
    assert!(!out.succeeded);
    assert!(matches!(
        out.client_error,
        Some(Error::InvalidCertificate(
            CertificateError::Expired | CertificateError::ExpiredContext { .. }
        ))
    ));
    assert_eq!(out.alert_description, Some(AlertDescription::CertificateExpired));
}

#[test]
fn wrong_hostname_maps_to_bad_certificate_alert() {
    let out = run_cert_scenario(CertScenario::WrongHostname);
    assert!(!out.succeeded);
    assert!(matches!(
        out.client_error,
        Some(Error::InvalidCertificate(
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. }
        ))
    ));
    assert_eq!(out.alert_description, Some(AlertDescription::BadCertificate));
}

#[test]
fn unknown_ca_maps_to_unknown_ca_alert() {
    let out = run_cert_scenario(CertScenario::UnknownCa);
    assert!(!out.succeeded);
    assert!(matches!(
        out.client_error,
        Some(Error::InvalidCertificate(CertificateError::UnknownIssuer))
    ));
    assert_eq!(out.alert_description, Some(AlertDescription::UnknownCA));
}

#[test]
fn alpn_mismatch_maps_to_no_application_protocol_alert() {
    let out = run_cert_scenario(CertScenario::AlpnMismatch);
    assert!(!out.succeeded);
    assert!(matches!(out.server_error, Some(Error::NoApplicationProtocol)));
    assert_eq!(
        out.alert_description,
        Some(AlertDescription::NoApplicationProtocol)
    );
}
