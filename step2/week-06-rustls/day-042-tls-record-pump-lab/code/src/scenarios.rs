use std::io;
use std::sync::Arc;

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
use rustls::crypto::ring;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{
    AlertDescription, CertificateError, ClientConfig, Error, InvalidMessage, RootCertStore,
    ServerConfig,
};
use time::{Duration, OffsetDateTime};

use crate::{BoundedTlsPump, PumpError, PumpLimits};

fn make_ca(cn: &str) -> CertifiedIssuer<'static, KeyPair> {
    let mut params = CertificateParams::new(Vec::new()).expect("ca params");
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.distinguished_name.push(rcgen::DnType::CommonName, cn);
    let key = KeyPair::generate().expect("ca key");
    CertifiedIssuer::self_signed(params, key).expect("ca cert")
}

fn make_leaf(
    san: &str,
    not_before: OffsetDateTime,
    not_after: OffsetDateTime,
    issuer: &CertifiedIssuer<'_, KeyPair>,
) -> (CertificateDer<'static>, Vec<u8>) {
    let mut params = CertificateParams::new(vec![san.to_string()]).expect("leaf params");
    params.not_before = not_before;
    params.not_after = not_after;
    let key = KeyPair::generate().expect("leaf key");
    let cert = params.signed_by(&key, issuer).expect("sign leaf");
    (cert.der().clone(), key.serialize_der())
}

#[allow(deprecated)]
fn ring_provider() -> rustls::crypto::CryptoProvider {
    ring::default_provider()
}

fn make_configs(
    trusted_ca: &CertifiedIssuer<'_, KeyPair>,
    leaf_der: CertificateDer<'static>,
    leaf_key_der: Vec<u8>,
) -> (Arc<ClientConfig>, Arc<ServerConfig>) {
    let mut roots = RootCertStore::empty();
    roots.add(trusted_ca.der().clone()).expect("root");
    let c_cfg = ClientConfig::builder_with_provider(Arc::new(ring_provider()))
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    let s_cfg = ServerConfig::builder_with_provider(Arc::new(ring_provider()))
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_no_client_auth()
        .with_single_cert(
            vec![leaf_der],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key_der)),
        )
        .expect("cert");
    (Arc::new(c_cfg), Arc::new(s_cfg))
}

#[derive(Debug, Clone)]
pub struct ScenarioReport {
    pub name: &'static str,
    pub succeeded: bool,
    pub client_error: Option<String>,
    pub server_error: Option<String>,
    pub mapped_alert: Option<AlertDescription>,
    pub peak_wire_bytes: usize,
    pub limit_bytes: usize,
    pub notes: String,
}

fn run_bad_cert_case(
    name: &'static str,
    cert_san: &str,
    days_offset_start: i64,
    days_offset_end: i64,
    use_untrusted_ca: bool,
) -> ScenarioReport {
    let now = OffsetDateTime::now_utc();
    let trusted_ca = make_ca("Pump Trusted CA");
    let untrusted_ca = make_ca("Pump Untrusted CA");
    let signer = if use_untrusted_ca {
        &untrusted_ca
    } else {
        &trusted_ca
    };
    let (leaf, key) = make_leaf(
        cert_san,
        now + Duration::days(days_offset_start),
        now + Duration::days(days_offset_end),
        signer,
    );
    let (c_cfg, s_cfg) = make_configs(&trusted_ca, leaf, key);
    let limits = PumpLimits {
        max_wire_queue_bytes: 16 * 1024,
        wire_chunk_size: 256,
        max_steps: 256,
    };
    let mut pump = BoundedTlsPump::new(c_cfg, s_cfg, "pump.service.example", limits);
    let err = pump.drive_handshake().expect_err("bad cert must fail");
    let (client_error, mapped_alert) = match err {
        PumpError::TlsClient(ref e) => (Some(format!("{e:?}")), pump.propagate_client_alert()),
        ref other => (Some(other.to_string()), None),
    };
    let expected_note = match &err {
        PumpError::TlsClient(Error::InvalidCertificate(
            CertificateError::Expired | CertificateError::ExpiredContext { .. },
        )) => "expired cert -> CertificateExpired",
        PumpError::TlsClient(Error::InvalidCertificate(
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. },
        )) => "wrong SAN -> BadCertificate",
        PumpError::TlsClient(Error::InvalidCertificate(CertificateError::UnknownIssuer)) => {
            "untrusted CA -> UnknownCA"
        }
        _ => "unexpected cert error",
    };

    ScenarioReport {
        name,
        succeeded: false,
        client_error,
        server_error: None,
        mapped_alert,
        peak_wire_bytes: pump.stats.peak_wire_bytes(),
        limit_bytes: limits.max_wire_queue_bytes,
        notes: expected_note.to_string(),
    }
}

pub fn run_all_scenarios() -> Vec<ScenarioReport> {
    let now = OffsetDateTime::now_utc();
    let trusted_ca = make_ca("Pump Trusted CA");
    let (valid_leaf, valid_key) = make_leaf(
        "pump.service.example",
        now - Duration::days(1),
        now + Duration::days(30),
        &trusted_ca,
    );
    let (c_cfg, s_cfg) = make_configs(&trusted_ca, valid_leaf, valid_key);

    let mut reports = Vec::new();

    // 1. Fragmented 1-byte delivery across handshake + 4 KiB payload + close_notify
    {
        let limits = PumpLimits {
            max_wire_queue_bytes: 16 * 1024,
            wire_chunk_size: 1,
            max_steps: 40_000,
        };
        let mut pump = BoundedTlsPump::new(c_cfg.clone(), s_cfg.clone(), "pump.service.example", limits);
        pump.drive_handshake().expect("1B handshake");
        let payload: Vec<u8> = (0..4096).map(|i| (i % 251) as u8).collect();
        let got = pump.transfer_c2s(&payload).expect("1B c2s");
        assert_eq!(got, payload);
        let echo = pump.transfer_s2c(b"echo-ok").expect("1B s2c");
        assert_eq!(echo, b"echo-ok");
        let (s_eof, c_eof) = pump.close_gracefully().expect("1B close");
        assert_eq!((s_eof, c_eof), (0, 0));
        reports.push(ScenarioReport {
            name: "fragmented_1byte",
            succeeded: true,
            client_error: None,
            server_error: None,
            mapped_alert: None,
            peak_wire_bytes: pump.stats.peak_wire_bytes(),
            limit_bytes: limits.max_wire_queue_bytes,
            notes: format!("steps={}, 4 KiB intact, clean EOF", pump.stats.steps),
        });
    }

    // 2-4. Bad certificate fault injections
    reports.push(run_bad_cert_case(
        "bad_cert_expired",
        "pump.service.example",
        -30,
        -1,
        false,
    ));
    reports.push(run_bad_cert_case(
        "bad_cert_wrong_name",
        "wrong.service.example",
        -1,
        30,
        false,
    ));
    reports.push(run_bad_cert_case(
        "bad_cert_unknown_ca",
        "pump.service.example",
        -1,
        30,
        true,
    ));

    // 5. Oversized TLS record
    {
        let limits = PumpLimits {
            max_wire_queue_bytes: 16 * 1024,
            wire_chunk_size: 256,
            max_steps: 256,
        };
        let mut pump = BoundedTlsPump::new(c_cfg.clone(), s_cfg.clone(), "pump.service.example", limits);
        pump.drive_handshake().expect("handshake");
        let oversized = [0x17u8, 0x03, 0x03, 0x48, 0x01, 0xAA, 0xBB];
        pump.server
            .read_tls(&mut io::Cursor::new(&oversized))
            .expect("read oversized");
        let s_err = pump
            .server
            .process_new_packets()
            .expect_err("oversized must fail");
        assert!(matches!(
            s_err,
            Error::InvalidMessage(InvalidMessage::MessageTooLarge)
        ));
        let alert = pump.propagate_server_alert();
        reports.push(ScenarioReport {
            name: "oversized_record",
            succeeded: false,
            client_error: None,
            server_error: Some(format!("{s_err:?}")),
            mapped_alert: alert,
            peak_wire_bytes: pump.stats.peak_wire_bytes(),
            limit_bytes: limits.max_wire_queue_bytes,
            notes: "0x4801 (18433B) -> MessageTooLarge / DecodeError".to_string(),
        });
    }

    // 6. Graceful close_notify
    {
        let limits = PumpLimits::default();
        let mut pump = BoundedTlsPump::new(c_cfg.clone(), s_cfg.clone(), "pump.service.example", limits);
        pump.drive_handshake().expect("handshake");
        let msg = b"final-message-before-close";
        let got = pump.transfer_c2s(msg).expect("transfer");
        assert_eq!(got, msg);
        let (s_eof, c_eof) = pump.close_gracefully().expect("close_notify");
        assert_eq!((s_eof, c_eof), (0, 0));
        reports.push(ScenarioReport {
            name: "close_notify_graceful",
            succeeded: true,
            client_error: None,
            server_error: None,
            mapped_alert: None,
            peak_wire_bytes: pump.stats.peak_wire_bytes(),
            limit_bytes: limits.max_wire_queue_bytes,
            notes: "mutual close_notify -> Ok(0) EOF".to_string(),
        });
    }

    // 7. Bounded wire queue overflow enforcement
    {
        let limits = PumpLimits {
            max_wire_queue_bytes: 256,
            wire_chunk_size: 64,
            max_steps: 256,
        };
        let mut pump = BoundedTlsPump::new(c_cfg, s_cfg, "pump.service.example", limits);
        let err = pump.flush_client().expect_err("must enforce wire queue bound");
        let peak = pump.stats.peak_wire_bytes();
        assert!(peak <= limits.max_wire_queue_bytes);
        reports.push(ScenarioReport {
            name: "wire_buffer_limit",
            succeeded: false,
            client_error: Some(err.to_string()),
            server_error: None,
            mapped_alert: None,
            peak_wire_bytes: peak,
            limit_bytes: limits.max_wire_queue_bytes,
            notes: "strict backpressure enforced".to_string(),
        });
    }

    reports
}
