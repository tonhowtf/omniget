use std::sync::LazyLock;
use std::sync::RwLock;

use crate::models::settings::ProxySettings;

static GLOBAL_PROXY: LazyLock<RwLock<ProxySettings>> =
    LazyLock::new(|| RwLock::new(ProxySettings::default()));

static PINNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CLIENT_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn client_epoch() -> u64 {
    CLIENT_EPOCH.load(std::sync::atomic::Ordering::Acquire)
}

pub fn init_proxy(proxy: ProxySettings) {
    if let Ok(mut guard) = GLOBAL_PROXY.write() {
        *guard = proxy;
        CLIENT_EPOCH.fetch_add(1, std::sync::atomic::Ordering::Release);
    }
}

pub fn pin_proxy(proxy: ProxySettings) {
    PINNED.store(true, std::sync::atomic::Ordering::SeqCst);
    init_proxy(proxy);
}

pub fn pool_in_use() -> bool {
    !PINNED.load(std::sync::atomic::Ordering::SeqCst) && crate::core::proxy_pool::active()
}

pub fn get_proxy_snapshot() -> ProxySettings {
    GLOBAL_PROXY.read().map(|g| g.clone()).unwrap_or_default()
}

pub fn proxy_url() -> Option<String> {
    if pool_in_use() {
        if let Some(pooled) = crate::core::proxy_pool::pick() {
            return Some(pooled);
        }
    }
    let proxy = get_proxy_snapshot();
    if !proxy.enabled || proxy.host.is_empty() {
        return None;
    }
    let scheme = match proxy.proxy_type.as_str() {
        "socks5" => "socks5",
        "https" => "https",
        _ => "http",
    };
    if !proxy.username.is_empty() {
        Some(format!(
            "{}://{}:{}@{}:{}",
            scheme, proxy.username, proxy.password, proxy.host, proxy.port
        ))
    } else {
        Some(format!("{}://{}:{}", scheme, proxy.host, proxy.port))
    }
}

// WHY: the shared proxy pool stays out, because these programs carry the person's own logins.
pub fn cli_proxy_env() -> Vec<(String, String)> {
    proxy_env(&get_proxy_snapshot())
}

fn proxy_env(proxy: &ProxySettings) -> Vec<(String, String)> {
    if !proxy.enabled || proxy.host.trim().is_empty() {
        return Vec::new();
    }
    let socks = proxy.proxy_type == "socks5";
    let scheme = match proxy.proxy_type.as_str() {
        "socks5" => "socks5h",
        "https" => "https",
        _ => "http",
    };
    let login = if proxy.username.is_empty() {
        String::new()
    } else {
        format!(
            "{}:{}@",
            urlencoding::encode(&proxy.username),
            urlencoding::encode(&proxy.password)
        )
    };
    let url = format!("{scheme}://{login}{}:{}", proxy.host.trim(), proxy.port);
    // WHY: Claude Code does not support a SOCKS address in HTTPS_PROXY.
    let names: &[&str] = if socks {
        &["ALL_PROXY", "all_proxy"]
    } else {
        &["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy"]
    };
    let mut env: Vec<(String, String)> = names
        .iter()
        .map(|name| (name.to_string(), url.clone()))
        .collect();
    for name in ["NO_PROXY", "no_proxy"] {
        env.push((name.into(), "localhost,127.0.0.1,::1".into()));
    }
    env
}

pub fn apply_proxy(
    builder: reqwest::ClientBuilder,
    proxy: &ProxySettings,
) -> reqwest::ClientBuilder {
    if !proxy.enabled || proxy.host.is_empty() {
        if proxy.bypass_system_proxy {
            return builder.no_proxy();
        }
        return builder;
    }
    let scheme = match proxy.proxy_type.as_str() {
        "socks5" => "socks5",
        "https" => "https",
        _ => "http",
    };
    let proxy_url = if !proxy.username.is_empty() {
        format!(
            "{}://{}:{}@{}:{}",
            scheme, proxy.username, proxy.password, proxy.host, proxy.port
        )
    } else {
        format!("{}://{}:{}", scheme, proxy.host, proxy.port)
    };
    match reqwest::Proxy::all(&proxy_url) {
        Ok(p) => builder.proxy(p),
        Err(e) => {
            tracing::warn!("Invalid proxy URL: {}", e);
            builder
        }
    }
}

pub(crate) struct PublicResolver;

impl reqwest::dns::Resolve for PublicResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let public: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|a| crate::core::egress::is_public(a.ip()))
                .collect();
            if public.is_empty() {
                return Err("the host resolves only to private addresses".into());
            }
            Ok(Box::new(public.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

pub fn is_local_target(url: &reqwest::Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(name)) => name == "localhost" || name.ends_with(".localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback() || ip.is_unspecified(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback() || ip.is_unspecified(),
        None => true,
    }
}

fn pool_route(target: &reqwest::Url) -> Option<reqwest::Url> {
    if is_local_target(target) {
        return None;
    }
    crate::core::proxy_pool::pick().and_then(|proxy| reqwest::Url::parse(&proxy).ok())
}

pub fn apply_global_proxy(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    let builder = builder
        .use_rustls_tls()
        .tcp_nodelay(true)
        .tcp_keepalive(Some(std::time::Duration::from_secs(30)));
    if pool_in_use() {
        return builder.proxy(reqwest::Proxy::custom(pool_route));
    }
    let proxy = get_proxy_snapshot();
    apply_proxy(builder, &proxy)
}

pub fn inject_ua_header(headers: &mut reqwest::header::HeaderMap, opts_ua: Option<&str>) {
    if let Some(ua) = opts_ua {
        if let Ok(v) = reqwest::header::HeaderValue::from_str(ua) {
            headers.insert(reqwest::header::USER_AGENT, v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn global_builder_is_pinned_to_rustls() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut b = [0u8; 512];
            let _ = s.read(&mut b).await;
            let _ = s
                .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n")
                .await;
        });
        let client = apply_global_proxy(reqwest::Client::builder().no_proxy())
            .build()
            .unwrap();
        let err = client
            .get(format!("https://127.0.0.1:{}/", addr.port()))
            .send()
            .await
            .unwrap_err();
        let mut chain = err.to_string();
        let mut source = std::error::Error::source(&err);
        while let Some(e) = source {
            chain.push_str(&format!(" | {e}"));
            source = e.source();
        }
        server.abort();
        assert!(!chain.contains("bad certificate format"), "{chain}");
        assert!(chain.to_lowercase().contains("corrupt message"), "{chain}");
    }

    #[test]
    fn the_pool_never_routes_requests_to_this_computer() {
        for local in [
            "http://127.0.0.1:47720/mcp",
            "http://localhost:1420/",
            "http://app.localhost/",
            "http://[::1]:8080/",
            "http://0.0.0.0:3000/",
        ] {
            assert!(is_local_target(&local.parse().unwrap()), "{local}");
        }
        for remote in [
            "https://example.com/",
            "http://192.168.0.10/",
            "http://10.0.0.1/",
        ] {
            assert!(!is_local_target(&remote.parse().unwrap()), "{remote}");
        }
    }

    #[test]
    fn platform_builders_go_through_apply_global_proxy() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/platforms");
        let mut files = vec![root.clone()];
        let mut offenders = Vec::new();
        while let Some(p) = files.pop() {
            if p.is_dir() {
                for e in std::fs::read_dir(&p).unwrap().flatten() {
                    files.push(e.path());
                }
                continue;
            }
            if p.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let src = std::fs::read_to_string(&p).unwrap();
            let src = src.split("#[cfg(test)]").next().unwrap_or("");
            let lines: Vec<&str> = src.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                let bare = ["Client::builder()", "Client::new()"].iter().any(|pat| {
                    line.match_indices(pat).any(|(at, _)| {
                        !line[..at]
                            .chars()
                            .next_back()
                            .is_some_and(|c| c.is_alphanumeric() || c == '_')
                    })
                });
                if !bare {
                    continue;
                }
                let lo = i.saturating_sub(3);
                let hi = (i + 12).min(lines.len());
                let ctx = lines[lo..hi].join("\n");
                if !ctx.contains("apply_global_proxy") && !ctx.contains("use_rustls_tls") {
                    offenders.push(format!("{}:{}", p.display(), i + 1));
                }
            }
        }
        assert!(offenders.is_empty(), "bare reqwest builders: {offenders:?}");
    }
}

#[cfg(test)]
mod cli_proxy_tests {
    use super::*;

    fn proxy(kind: &str) -> ProxySettings {
        ProxySettings {
            enabled: true,
            proxy_type: kind.into(),
            host: "proxy.example".into(),
            port: 8080,
            username: "ana".into(),
            password: "p@ss/1".into(),
            ..Default::default()
        }
    }

    #[test]
    fn an_assistant_opened_by_the_app_gets_the_proxy() {
        let env = proxy_env(&proxy("http"));
        let mut cmd = std::process::Command::new("claude");
        cmd.envs(env);
        let got = |name: &str| {
            cmd.get_envs()
                .find(|(k, _)| *k == name)
                .and_then(|(_, v)| v)
                .map(|v| v.to_string_lossy().into_owned())
        };
        let sent = reqwest::Url::parse(&got("HTTPS_PROXY").unwrap()).unwrap();
        assert_eq!((sent.scheme(), sent.port()), ("http", Some(8080)));
        assert_eq!(sent.username(), "ana");
        assert_eq!(sent.host_str(), Some("proxy.example"));
        let password = urlencoding::decode(sent.password().unwrap()).unwrap();
        assert_eq!(password, "p@ss/1");
        assert!(got("NO_PROXY").unwrap().contains("127.0.0.1"));
    }

    #[test]
    fn a_socks_proxy_is_not_put_where_it_breaks_the_assistant() {
        let env = proxy_env(&proxy("socks5"));
        assert!(env
            .iter()
            .all(|(name, _)| !name.eq_ignore_ascii_case("https_proxy")));
        assert!(env
            .iter()
            .any(|(name, url)| name == "ALL_PROXY" && url.starts_with("socks5h://")));
        assert!(proxy_env(&ProxySettings::default()).is_empty());
    }

    #[test]
    fn every_place_that_opens_an_assistant_passes_the_proxy() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for file in [
            "src/core/llm/acp.rs",
            "src/core/llm/drivers/acp/proc.rs",
            "src/core/llm/drivers/claude/supervisor.rs",
            "src/core/llm/drivers/codex/supervisor.rs",
            "src/core/llm/cli_runtime/session.rs",
            "../src/pty/portable.rs",
        ] {
            let source = std::fs::read_to_string(root.join(file)).unwrap();
            assert!(source.contains("cli_proxy_env()"), "{file}");
        }
    }
}
