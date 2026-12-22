use std::io::{self, Read, Write};
use std::sync::Arc;

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
use rustls::crypto::ring;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::{
    AlertDescription, ClientConfig, ClientConnection, Error, RootCertStore, ServerConfig,
    ServerConnection,
};
use time::{Duration, OffsetDateTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertScenario {
    ValidWithAlpn,
    ExpiredCert,
    WrongHostname,
    UnknownCa,
    AlpnMismatch,
}

#[derive(Debug)]
pub struct VerificationOutcome {
    pub scenario: CertScenario,
    pub succeeded: bool,
    pub server_sni: Option<String>,
    pub negotiated_alpn: Option<Vec<u8>>,
    pub client_error: Option<Error>,
    pub server_error: Option<Error>,
    pub alert_description: Option<AlertDescription>,
}

fn make_ca(cn: &str) -> CertifiedIssuer<'static, KeyPair> {
    let mut params = CertificateParams::new(Vec::new()).expect("ca params");
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, cn);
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

fn drain<D: rustls::SideData>(conn: &mut rustls::ConnectionCommon<D>) -> Vec<u8> {
    let mut out = Vec::new();
    while conn.wants_write() {
        let n = conn.write_tls(&mut out).expect("write_tls");
        if n == 0 {
            break;
        }
    }
    out
}

fn alert_from_err(err: &Error) -> Option<AlertDescription> {
    match err {
        Error::AlertReceived(desc) => Some(*desc),
        _ => None,
    }
}

pub fn run_cert_scenario(scenario: CertScenario) -> VerificationOutcome {
    let now = OffsetDateTime::now_utc();
    let trusted_ca = make_ca("Trusted Lab CA");
    let untrusted_ca = make_ca("Untrusted Shadow CA");

    let target_sni = "api.service.example";
    let (leaf_der, leaf_key_der, client_alpn, server_alpn) = match scenario {
        CertScenario::ValidWithAlpn => {
            let (c, k) = make_leaf(
                target_sni,
                now - Duration::days(1),
                now + Duration::days(30),
                &trusted_ca,
            );
            (c, k, vec![b"h2".to_vec(), b"http/1.1".to_vec()], vec![b"h2".to_vec()])
        }
        CertScenario::ExpiredCert => {
            let (c, k) = make_leaf(
                target_sni,
                now - Duration::days(30),
                now - Duration::days(1),
                &trusted_ca,
            );
            (c, k, Vec::new(), Vec::new())
        }
        CertScenario::WrongHostname => {
            let (c, k) = make_leaf(
                "other.service.example",
                now - Duration::days(1),
                now + Duration::days(30),
                &trusted_ca,
            );
            (c, k, Vec::new(), Vec::new())
        }
        CertScenario::UnknownCa => {
            let (c, k) = make_leaf(
                target_sni,
                now - Duration::days(1),
                now + Duration::days(30),
                &untrusted_ca,
            );
            (c, k, Vec::new(), Vec::new())
        }
        CertScenario::AlpnMismatch => {
            let (c, k) = make_leaf(
                target_sni,
                now - Duration::days(1),
                now + Duration::days(30),
                &trusted_ca,
            );
            (c, k, vec![b"h2".to_vec()], vec![b"http/1.1".to_vec()])
        }
    };

    let mut roots = RootCertStore::empty();
    roots.add(trusted_ca.der().clone()).expect("root");

    let mut c_cfg = ClientConfig::builder_with_provider(Arc::new(ring_provider()))
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    c_cfg.alpn_protocols = client_alpn;

    let mut s_cfg = ServerConfig::builder_with_provider(Arc::new(ring_provider()))
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_no_client_auth()
        .with_single_cert(
            vec![leaf_der],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key_der)),
        )
        .expect("server cert");
    s_cfg.alpn_protocols = server_alpn;

    let mut client = ClientConnection::new(
        Arc::new(c_cfg),
        ServerName::try_from(target_sni.to_string()).expect("sni"),
    )
    .expect("client");
    let mut server = ServerConnection::new(Arc::new(s_cfg)).expect("server");

    let mut client_error = None;
    let mut server_error = None;
    let mut alert_description = None;

    for _ in 0..16 {
        let c2s = drain(&mut client);
        if !c2s.is_empty() {
            server.read_tls(&mut io::Cursor::new(&c2s)).expect("s read");
            if let Err(se) = server.process_new_packets() {
                alert_description = alert_description.or_else(|| alert_from_err(&se));
                server_error = Some(se);
                let alert = drain(&mut server);
                if !alert.is_empty() {
                    client.read_tls(&mut io::Cursor::new(&alert)).expect("c alert");
                    if let Err(ce) = client.process_new_packets() {
                        alert_description = alert_description.or_else(|| alert_from_err(&ce));
                        client_error = Some(ce);
                    }
                }
                break;
            }
        }

        let s2c = drain(&mut server);
        if !s2c.is_empty() {
            client.read_tls(&mut io::Cursor::new(&s2c)).expect("c read");
            if let Err(ce) = client.process_new_packets() {
                alert_description = alert_description.or_else(|| alert_from_err(&ce));
                client_error = Some(ce);
                let alert = drain(&mut client);
                if !alert.is_empty() {
                    server.read_tls(&mut io::Cursor::new(&alert)).expect("s alert");
                    if let Err(se) = server.process_new_packets() {
                        alert_description = alert_description.or_else(|| alert_from_err(&se));
                        server_error = Some(se);
                    }
                }
                break;
            }
        }

        if !client.is_handshaking()
            && !server.is_handshaking()
            && !client.wants_write()
            && !server.wants_write()
        {
            break;
        }
    }

    let succeeded = client_error.is_none()
        && server_error.is_none()
        && !client.is_handshaking()
        && !server.is_handshaking();

    if succeeded {
        let ping = b"cert-ok";
        client.writer().write_all(ping).expect("write");
        let wire = drain(&mut client);
        server.read_tls(&mut io::Cursor::new(&wire)).expect("read");
        server.process_new_packets().expect("proc");
        let mut got = vec![0u8; ping.len()];
        server.reader().read_exact(&mut got).expect("read_exact");
        assert_eq!(got, ping);
    }

    VerificationOutcome {
        scenario,
        succeeded,
        server_sni: server.server_name().map(str::to_string),
        negotiated_alpn: client.alpn_protocol().map(|b| b.to_vec()),
        client_error,
        server_error,
        alert_description,
    }
}

pub fn run_all_scenarios() -> Vec<VerificationOutcome> {
    [
        CertScenario::ValidWithAlpn,
        CertScenario::ExpiredCert,
        CertScenario::WrongHostname,
        CertScenario::UnknownCa,
        CertScenario::AlpnMismatch,
    ]
    .into_iter()
    .map(run_cert_scenario)
    .collect()
}
