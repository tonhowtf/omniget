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
    Arc::new(fallback)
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
