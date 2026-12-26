use std::sync::{Arc, OnceLock};

use base64::Engine as _;
use omniget_core::core::peer::identity::Identity;
use omniget_core::core::peer::tls::pin_of_cert;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio_rustls::rustls;

#[derive(Serialize, Deserialize)]
struct Stored {
    seed: String,
    cert: String,
}

fn path() -> Option<std::path::PathBuf> {
    Some(
        omniget_core::core::paths::app_data_dir()?
            .join("remote")
            .join("tls.json"),
    )
}

fn load_or_create() -> Result<Identity, String> {
    let p = path().ok_or("REMOTE_TLS: no app data dir")?;
    let b64 = base64::engine::general_purpose::STANDARD;
    let stored: Option<Stored> = std::fs::read(&p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    let restored = stored.and_then(|s| {
        let seed: [u8; 32] = b64.decode(&s.seed).ok()?.try_into().ok()?;
        Identity::restore(&seed, b64.decode(&s.cert).ok()?).ok()
    });
    if let Some(identity) = restored {
        return Ok(identity);
    }
    let (seed, identity) = Identity::generate().map_err(|e| format!("REMOTE_TLS: {e}"))?;
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let body = serde_json::to_vec(&Stored {
        seed: b64.encode(seed),
        cert: b64.encode(&identity.cert_der),
    })
    .map_err(|e| e.to_string())?;
    super::write_private(&p, &body).map_err(|e| format!("REMOTE_TLS: {e}"))?;
    Ok(identity)
}

#[cfg(test)]
pub fn ephemeral() -> Identity {
    Identity::generate().expect("a fresh device key").1
}

pub fn identity() -> Result<&'static Identity, String> {
    static ID: OnceLock<Result<Identity, String>> = OnceLock::new();
    ID.get_or_init(load_or_create)
        .as_ref()
        .map_err(|e| e.clone())
}

pub fn acceptor() -> Result<tokio_rustls::TlsAcceptor, String> {
    static ACC: OnceLock<Result<tokio_rustls::TlsAcceptor, String>> = OnceLock::new();
    ACC.get_or_init(|| {
        let id = identity()?;
        let mut cfg = omniget_core::core::tls_config::server()
            .with_no_client_auth()
            .with_single_cert(
                vec![rustls::pki_types::CertificateDer::from(id.cert_der.clone())],
                rustls::pki_types::PrivateKeyDer::Pkcs8(
                    rustls::pki_types::PrivatePkcs8KeyDer::from(id.key_pkcs8.clone()),
                ),
            )
            .map_err(|e| format!("REMOTE_TLS: {e}"))?;
        cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        Ok(tokio_rustls::TlsAcceptor::from(Arc::new(cfg)))
    })
    .clone()
}

pub fn info() -> Value {
    match identity() {
        Ok(id) => json!({
            "pin": format!("sha256/{}", id.pin),
            "pinHex": id.pin_hex,
            "algorithm": "ed25519",
            "sameport": true,
        }),
        Err(_) => Value::Null,
    }
}

#[derive(Debug)]
struct Pinned {
    pin: String,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl rustls::client::danger::ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        match pin_of_cert(end_entity.as_ref()) {
            Some(p) if p == self.pin => Ok(rustls::client::danger::ServerCertVerified::assertion()),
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

pub fn pinned_client(pin: &str) -> rustls::ClientConfig {
    let pin = pin.trim_start_matches("sha256/").to_string();
    let builder = omniget_core::core::tls_config::client();
    let provider = Arc::clone(builder.crypto_provider());
    let mut cfg = builder
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned { pin, provider }))
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    cfg
}
