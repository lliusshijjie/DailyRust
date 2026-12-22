use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::{
    AlertDescription, CipherSuite, ClientConfig, ClientConnection, Error, KeyLog, ProtocolVersion,
    RootCertStore, ServerConfig, ServerConnection, SupportedProtocolVersion,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderKind {
    Ring,
    AwsLcRs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionPolicy {
    Default,
    Tls13Only,
    Tls12Only,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuitePolicy {
    AllDefault,
    Tls13Aes128Only,
    Tls13ChaCha20Only,
    Tls12EcdsaAes128Only,
}

#[derive(Debug, Clone, Copy)]
pub struct EndpointSpec {
    pub provider: ProviderKind,
    pub versions: VersionPolicy,
    pub suites: SuitePolicy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPhaseEntry {
    pub label: String,
    pub secret_len: usize,
}

/// Records TLS key-schedule phase labels and secret lengths without retaining raw secret bytes.
#[derive(Debug, Default)]
pub struct KeyPhaseLog {
    entries: Mutex<Vec<KeyPhaseEntry>>,
}

impl KeyPhaseLog {
    pub fn snapshot(&self) -> Vec<KeyPhaseEntry> {
        self.entries.lock().expect("keylog mutex").clone()
    }
}

impl KeyLog for KeyPhaseLog {
    fn log(&self, label: &str, _client_random: &[u8], secret: &[u8]) {
        self.entries.lock().expect("keylog mutex").push(KeyPhaseEntry {
            label: label.to_string(),
            secret_len: secret.len(),
        });
    }
}

#[allow(deprecated)]
fn build_provider(kind: ProviderKind, suite_policy: SuitePolicy) -> Arc<CryptoProvider> {
    let mut provider = match kind {
        ProviderKind::Ring => rustls::crypto::ring::default_provider(),
        ProviderKind::AwsLcRs => rustls::crypto::aws_lc_rs::default_provider(),
    };
    provider.cipher_suites = match suite_policy {
        SuitePolicy::AllDefault => provider.cipher_suites,
        SuitePolicy::Tls13Aes128Only => provider
            .cipher_suites
            .into_iter()
            .filter(|s| s.suite() == CipherSuite::TLS13_AES_128_GCM_SHA256)
            .collect(),
        SuitePolicy::Tls13ChaCha20Only => provider
            .cipher_suites
            .into_iter()
            .filter(|s| s.suite() == CipherSuite::TLS13_CHACHA20_POLY1305_SHA256)
            .collect(),
        SuitePolicy::Tls12EcdsaAes128Only => provider
            .cipher_suites
            .into_iter()
            .filter(|s| s.suite() == CipherSuite::TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256)
            .collect(),
    };
    Arc::new(provider)
}

const TLS13_ONLY: &[&SupportedProtocolVersion] = &[&rustls::version::TLS13];
const TLS12_ONLY: &[&SupportedProtocolVersion] = &[&rustls::version::TLS12];

fn protocol_versions(policy: VersionPolicy) -> &'static [&'static SupportedProtocolVersion] {
    match policy {
        VersionPolicy::Default => rustls::DEFAULT_VERSIONS,
        VersionPolicy::Tls13Only => TLS13_ONLY,
        VersionPolicy::Tls12Only => TLS12_ONLY,
    }
}

#[derive(Debug)]
pub struct NegotiationOutcome {
    pub name: &'static str,
    pub client_provider: ProviderKind,
    pub server_provider: ProviderKind,
    pub succeeded: bool,
    pub protocol_version: Option<ProtocolVersion>,
    pub cipher_suite: Option<CipherSuite>,
    pub client_key_phases: Vec<KeyPhaseEntry>,
    pub server_key_phases: Vec<KeyPhaseEntry>,
    pub client_error: Option<Error>,
    pub server_error: Option<Error>,
    pub observed_alert: Option<AlertDescription>,
}

fn drain_to_vec<D: rustls::SideData>(conn: &mut rustls::ConnectionCommon<D>) -> Vec<u8> {
    let mut out = Vec::new();
    while conn.wants_write() {
        let n = conn.write_tls(&mut out).expect("write_tls");
        if n == 0 {
            break;
        }
    }
    out
}

fn extract_alert(err: &Error) -> Option<AlertDescription> {
    match err {
        Error::AlertReceived(desc) => Some(*desc),
        _ => None,
    }
}

pub fn run_negotiation(
    name: &'static str,
    client_spec: EndpointSpec,
    server_spec: EndpointSpec,
) -> NegotiationOutcome {
    let dns = "provider.local";
    let mut ca_params = CertificateParams::new(Vec::new()).expect("ca params");
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca_key = KeyPair::generate().expect("ca key");
    let ca = CertifiedIssuer::self_signed(ca_params, ca_key).expect("ca cert");

    let leaf_params = CertificateParams::new(vec![dns.to_string()]).expect("leaf params");
    let leaf_key = KeyPair::generate().expect("leaf key");
    let leaf = leaf_params.signed_by(&leaf_key, &ca).expect("leaf cert");

    let mut roots = RootCertStore::empty();
    roots.add(ca.der().clone()).expect("root");

    let client_keylog = Arc::new(KeyPhaseLog::default());
    let server_keylog = Arc::new(KeyPhaseLog::default());

    let mut c_cfg =
        ClientConfig::builder_with_provider(build_provider(client_spec.provider, client_spec.suites))
            .with_protocol_versions(protocol_versions(client_spec.versions))
            .expect("client versions")
            .with_root_certificates(roots)
            .with_no_client_auth();
    c_cfg.key_log = client_keylog.clone();

    let mut s_cfg =
        ServerConfig::builder_with_provider(build_provider(server_spec.provider, server_spec.suites))
            .with_protocol_versions(protocol_versions(server_spec.versions))
            .expect("server versions")
            .with_no_client_auth()
            .with_single_cert(
                vec![leaf.der().clone()],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der())),
            )
            .expect("server cert");
    s_cfg.key_log = server_keylog.clone();

    let mut client = ClientConnection::new(
        Arc::new(c_cfg),
        ServerName::try_from(dns.to_string()).expect("sni"),
    )
    .expect("client conn");
    let mut server = ServerConnection::new(Arc::new(s_cfg)).expect("server conn");

    let mut client_error = None;
    let mut server_error = None;
    let mut observed_alert = None;

    for _ in 0..16 {
        let c2s = drain_to_vec(&mut client);
        if !c2s.is_empty() {
            server.read_tls(&mut io::Cursor::new(&c2s)).expect("s read");
            if let Err(se) = server.process_new_packets() {
                observed_alert = observed_alert.or_else(|| extract_alert(&se));
                server_error = Some(se);
                let alert = drain_to_vec(&mut server);
                if !alert.is_empty() {
                    client.read_tls(&mut io::Cursor::new(&alert)).expect("c alert");
                    if let Err(ce) = client.process_new_packets() {
                        observed_alert = observed_alert.or_else(|| extract_alert(&ce));
                        client_error = Some(ce);
                    }
                }
                break;
            }
        }

        let s2c = drain_to_vec(&mut server);
        if !s2c.is_empty() {
            client.read_tls(&mut io::Cursor::new(&s2c)).expect("c read");
            if let Err(ce) = client.process_new_packets() {
                observed_alert = observed_alert.or_else(|| extract_alert(&ce));
                client_error = Some(ce);
                let alert = drain_to_vec(&mut client);
                if !alert.is_empty() {
                    server.read_tls(&mut io::Cursor::new(&alert)).expect("s alert");
                    if let Err(se) = server.process_new_packets() {
                        observed_alert = observed_alert.or_else(|| extract_alert(&se));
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
        let probe = b"provider-ok";
        client.writer().write_all(probe).expect("write probe");
        let wire = drain_to_vec(&mut client);
        server.read_tls(&mut io::Cursor::new(&wire)).expect("s read probe");
        server.process_new_packets().expect("s proc probe");
        let mut got = vec![0u8; probe.len()];
        server.reader().read_exact(&mut got).expect("s read_exact");
        assert_eq!(got, probe);
    }

    NegotiationOutcome {
        name,
        client_provider: client_spec.provider,
        server_provider: server_spec.provider,
        succeeded,
        protocol_version: client.protocol_version(),
        cipher_suite: client.negotiated_cipher_suite().map(|s| s.suite()),
        client_key_phases: client_keylog.snapshot(),
        server_key_phases: server_keylog.snapshot(),
        client_error,
        server_error,
        observed_alert,
    }
}

pub fn run_scenario_matrix() -> Vec<NegotiationOutcome> {
    vec![
        run_negotiation(
            "ring_to_ring_default",
            EndpointSpec {
                provider: ProviderKind::Ring,
                versions: VersionPolicy::Default,
                suites: SuitePolicy::AllDefault,
            },
            EndpointSpec {
                provider: ProviderKind::Ring,
                versions: VersionPolicy::Default,
                suites: SuitePolicy::AllDefault,
            },
        ),
        run_negotiation(
            "aws_to_aws_default",
            EndpointSpec {
                provider: ProviderKind::AwsLcRs,
                versions: VersionPolicy::Default,
                suites: SuitePolicy::AllDefault,
            },
            EndpointSpec {
                provider: ProviderKind::AwsLcRs,
                versions: VersionPolicy::Default,
                suites: SuitePolicy::AllDefault,
            },
        ),
        run_negotiation(
            "ring_to_aws_interop",
            EndpointSpec {
                provider: ProviderKind::Ring,
                versions: VersionPolicy::Tls13Only,
                suites: SuitePolicy::AllDefault,
            },
            EndpointSpec {
                provider: ProviderKind::AwsLcRs,
                versions: VersionPolicy::Tls13Only,
                suites: SuitePolicy::AllDefault,
            },
        ),
        run_negotiation(
            "aws_to_ring_tls12_ecdsa",
            EndpointSpec {
                provider: ProviderKind::AwsLcRs,
                versions: VersionPolicy::Tls12Only,
                suites: SuitePolicy::Tls12EcdsaAes128Only,
            },
            EndpointSpec {
                provider: ProviderKind::Ring,
                versions: VersionPolicy::Tls12Only,
                suites: SuitePolicy::Tls12EcdsaAes128Only,
            },
        ),
        run_negotiation(
            "suite_mismatch_tls13",
            EndpointSpec {
                provider: ProviderKind::Ring,
                versions: VersionPolicy::Tls13Only,
                suites: SuitePolicy::Tls13ChaCha20Only,
            },
            EndpointSpec {
                provider: ProviderKind::AwsLcRs,
                versions: VersionPolicy::Tls13Only,
                suites: SuitePolicy::Tls13Aes128Only,
            },
        ),
        run_negotiation(
            "version_mismatch_13_vs_12",
            EndpointSpec {
                provider: ProviderKind::Ring,
                versions: VersionPolicy::Tls13Only,
                suites: SuitePolicy::AllDefault,
            },
            EndpointSpec {
                provider: ProviderKind::AwsLcRs,
                versions: VersionPolicy::Tls12Only,
                suites: SuitePolicy::Tls12EcdsaAes128Only,
            },
        ),
    ]
}
