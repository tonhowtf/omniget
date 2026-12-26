use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use dashmap::DashMap;
use sha2::{Digest, Sha256};

use super::types::PeerError;

const MAX_POOLED_CLIENTS: usize = 32;
const ED25519_SPKI: [u8; 12] = [
    0x30, 0x2A, 0x30, 0x05, 0x06, 0x03, 0x2B, 0x65, 0x70, 0x03, 0x21, 0x00,
];

pub fn pin_of_cert(der: &[u8]) -> Option<String> {
    let cert = rustls::pki_types::CertificateDer::from(der);
    let parsed = rustls::server::ParsedCertificate::try_from(&cert).ok()?;
    let spki = parsed.subject_public_key_info();
    (spki.as_ref().starts_with(&ED25519_SPKI) && spki.as_ref().len() == 44)
        .then(|| base64::engine::general_purpose::STANDARD.encode(Sha256::digest(spki.as_ref())))
}

pub fn normalize_pin(pin: &str) -> Result<String, PeerError> {
    let clean = pin.trim().trim_start_matches("sha256/").trim();
    if clean.len() < 32 || clean.len() > 80 {
        return Err(PeerError::InvalidInput("invalid sha256 pin".into()));
    }
    Ok(clean.to_string())
}

#[derive(Debug)]
struct PinnedVerifier {
    pin: Option<String>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl rustls::client::danger::ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        match pin_of_cert(end_entity.as_ref()) {
            Some(p) if self.pin.as_ref().is_none_or(|pin| *pin == p) => {
                Ok(rustls::client::danger::ServerCertVerified::assertion())
            }
            _ => Err(rustls::Error::General("certificate pin mismatch".into())),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn config(pin: Option<String>) -> rustls::ClientConfig {
    let builder = crate::core::tls_config::client();
    let provider = Arc::clone(builder.crypto_provider());
    let mut cfg = builder
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedVerifier { pin, provider }))
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    cfg
}

pub fn pinned_client_config(pin: &str) -> Result<rustls::ClientConfig, PeerError> {
    normalize_pin(pin).map(|pin| config(Some(pin)))
}

pub async fn pin_at(base: &str) -> Result<String, PeerError> {
    let url = url::Url::parse(base).map_err(|e| PeerError::InvalidUrl(e.to_string()))?;
    let host = url.host_str().unwrap_or_default().trim_matches(['[', ']']);
    let port = url.port_or_known_default().unwrap_or(443);
    let name = rustls::pki_types::ServerName::try_from(host.to_string())
        .map_err(|e| PeerError::InvalidUrl(e.to_string()))?;
    let hello = async {
        let tcp = tokio::net::TcpStream::connect((host, port)).await?;
        tokio_rustls::TlsConnector::from(Arc::new(config(None)))
            .connect(name, tcp)
            .await
    };
    let tls = tokio::time::timeout(Duration::from_secs(10), hello)
        .await
        .map_err(|_| PeerError::Timeout(format!("{base} did not answer")))?
        .map_err(|e| PeerError::Transport(format!("{base}: {e}")))?;
    tls.get_ref()
        .1
        .peer_certificates()
        .and_then(|chain| pin_of_cert(chain.first()?))
        .ok_or_else(|| PeerError::Transport("that computer showed no certificate".into()))
}

pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || (o[0] == 100 && (64..128).contains(&o[1]))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_ip(IpAddr::V4(v4));
            }
            let s0 = v6.segments()[0];
            v6.is_loopback() || (s0 & 0xfe00) == 0xfc00 || (s0 & 0xffc0) == 0xfe80
        }
    }
}

pub fn is_private_host(host: &str) -> bool {
    let clean = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if clean.is_empty() {
        return false;
    }
    if let Ok(ip) = clean.parse::<IpAddr>() {
        return is_private_ip(ip);
    }
    clean == "localhost" || clean.ends_with(".local") || clean.ends_with(".ts.net")
}

pub fn validate_lan_url(raw: &str) -> Result<String, PeerError> {
    let trimmed = raw.trim().trim_end_matches('/');
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let parsed = url::Url::parse(&with_scheme)
        .map_err(|e| PeerError::InvalidUrl(format!("{raw:?}: {e}")))?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(PeerError::InvalidUrl(format!(
            "unsupported scheme {scheme:?}"
        )));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| PeerError::InvalidUrl("missing host".into()))?;
    if !is_private_host(host) {
        return Err(PeerError::HostNotPrivate(format!(
            "{host} is not a private LAN, .local, or .ts.net address"
        )));
    }
    let port = parsed.port().unwrap_or(47740);
    let formatted_host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    Ok(format!("https://{formatted_host}:{port}"))
}

pub struct ClientPool {
    clients: DashMap<String, reqwest::Client>,
}

impl Default for ClientPool {
    fn default() -> Self {
        Self::new()
    }
}

impl ClientPool {
    pub fn new() -> Self {
        Self {
            clients: DashMap::new(),
        }
    }

    pub fn pinned(&self, pin: &str) -> Result<reqwest::Client, PeerError> {
        let norm = normalize_pin(pin)?;
        if let Some(existing) = self.clients.get(&norm) {
            return Ok(existing.clone());
        }
        if self.clients.len() >= MAX_POOLED_CLIENTS {
            self.clients.clear();
        }
        let tls_cfg = pinned_client_config(&norm)?;
        let client = reqwest::Client::builder()
            .no_proxy()
            .tcp_nodelay(true)
            .pool_idle_timeout(Duration::from_secs(120))
            .pool_max_idle_per_host(8)
            .connect_timeout(Duration::from_secs(5))
            .http2_keep_alive_interval(Some(Duration::from_secs(15)))
            .http2_keep_alive_timeout(Duration::from_secs(10))
            .http2_keep_alive_while_idle(true)
            .http2_initial_stream_window_size(Some(2 * 1024 * 1024))
            .http2_initial_connection_window_size(Some(4 * 1024 * 1024))
            .use_preconfigured_tls(tls_cfg)
            .build()
            .map_err(|e| PeerError::Transport(format!("http client build: {e}")))?;
        self.clients.insert(norm, client.clone());
        Ok(client)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_private_lan_hosts_and_normalizes_https() {
        assert_eq!(
            validate_lan_url("192.168.1.42:47740").unwrap(),
            "https://192.168.1.42:47740"
        );
        assert_eq!(
            validate_lan_url("http://10.0.0.5:47740/").unwrap(),
            "https://10.0.0.5:47740"
        );
        assert_eq!(
            validate_lan_url("mac-studio.local").unwrap(),
            "https://mac-studio.local:47740"
        );
        assert_eq!(
            validate_lan_url("https://devbox.tailnet.ts.net:47740").unwrap(),
            "https://devbox.tailnet.ts.net:47740"
        );
        assert_eq!(
            validate_lan_url("127.0.0.1:47740").unwrap(),
            "https://127.0.0.1:47740"
        );
    }

    #[test]
    fn rejects_public_ips_and_domains() {
        assert!(matches!(
            validate_lan_url("https://8.8.8.8:47740"),
            Err(PeerError::HostNotPrivate(_))
        ));
        assert!(matches!(
            validate_lan_url("https://example.com:47740"),
            Err(PeerError::HostNotPrivate(_))
        ));
        assert!(matches!(
            validate_lan_url("https://1.1.1.1"),
            Err(PeerError::HostNotPrivate(_))
        ));
        assert!(matches!(
            validate_lan_url("ftp://192.168.1.10:21"),
            Err(PeerError::InvalidUrl(_))
        ));
    }

    #[test]
    fn pinned_tls_uses_the_shared_ring_defaults() {
        use rustls::crypto::{ring, CryptoProvider};

        let config = pinned_client_config("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap();
        let provider = config.crypto_provider();
        assert!(Arc::ptr_eq(
            provider,
            CryptoProvider::get_default().unwrap()
        ));
        assert!(provider
            .cipher_suites
            .iter()
            .map(|s| s.suite())
            .eq(ring::DEFAULT_CIPHER_SUITES.iter().map(|s| s.suite())));
        assert!(provider
            .kx_groups
            .iter()
            .map(|g| g.name())
            .eq(ring::DEFAULT_KX_GROUPS.iter().map(|g| g.name())));
        assert_eq!(
            config.alpn_protocols,
            [b"h2".to_vec(), b"http/1.1".to_vec()]
        );
    }

    #[test]
    fn rejects_malformed_pin() {
        assert!(normalize_pin("short").is_err());
        assert_eq!(
            normalize_pin("sha256/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap(),
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="
        );
    }
}
