use rustls::{crypto::CryptoProvider, ClientConfig, ConfigBuilder, ServerConfig, WantsVerifier};
use std::sync::Arc;

fn provider() -> Arc<CryptoProvider> {
    if let Some(provider) = CryptoProvider::get_default() {
        return Arc::clone(provider);
    }
    #[expect(
        deprecated,
        reason = "ring is the only TLS provider enabled in this workspace"
    )]
    let fallback = rustls::crypto::ring::default_provider();
    // Another thread may have installed the provider first.
    let _ = fallback.install_default();
    Arc::clone(CryptoProvider::get_default().expect("a TLS provider was installed"))
}

pub fn client() -> ConfigBuilder<ClientConfig, WantsVerifier> {
    ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .expect("the TLS provider supports the default protocol versions")
}

pub fn server() -> ConfigBuilder<ServerConfig, WantsVerifier> {
    ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .expect("the TLS provider supports the default protocol versions")
}

#[cfg(test)]
#[test]
fn clients_and_servers_share_the_process_provider() {
    let client = std::thread::spawn(client);
    let server = server();
    let client = client.join().unwrap();
    let default = CryptoProvider::get_default().unwrap();
    assert!(Arc::ptr_eq(default, client.crypto_provider()));
    assert!(Arc::ptr_eq(default, server.crypto_provider()));
}
