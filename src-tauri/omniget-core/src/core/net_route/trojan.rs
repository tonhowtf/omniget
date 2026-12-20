use std::sync::Arc;

use anyhow::{anyhow, Context};
use sha2::{Digest, Sha224};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio_rustls::rustls;

use super::route::Route;
use super::tunnel::{socks_addr, BoxStream, Target};

pub async fn connect(tcp: TcpStream, route: &Route, target: &Target) -> anyhow::Result<BoxStream> {
    let password = route.required_password()?;
    let sni = route.sni.clone().unwrap_or_else(|| route.host.clone());
    let mut tls = tls_connect(tcp, &sni).await?;
    let mut head = Vec::with_capacity(96);
    // WHY: Trojan requires SHA-224 on the wire after TLS peer verification.
    let hash = Sha224::digest(password.as_bytes());
    head.extend_from_slice(hex::encode(hash).as_bytes());
    head.extend_from_slice(b"\r\n\x01");
    head.extend(socks_addr(target));
    head.extend_from_slice(b"\r\n");
    tls.write_all(&head).await.context("Trojan handshake")?;
    Ok(Box::pin(tls))
}

async fn tls_connect(
    tcp: TcpStream,
    sni: &str,
) -> anyhow::Result<tokio_rustls::client::TlsStream<TcpStream>> {
    let config = client_config();
    let name = rustls::pki_types::ServerName::try_from(sni.to_string())
        .map_err(|_| anyhow!("invalid TLS server name {sni}"))?;
    tokio_rustls::TlsConnector::from(config)
        .connect(name, tcp)
        .await
        .with_context(|| format!("TLS handshake with {sni}"))
}

fn client_config() -> Arc<rustls::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let mut cfg = crate::core::tls_config::client()
        .with_root_certificates(roots)
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Arc::new(cfg)
}
