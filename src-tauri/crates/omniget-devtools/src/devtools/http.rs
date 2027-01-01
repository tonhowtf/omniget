use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use omniget_core::core::egress::is_public;

use super::{cap_chars, output_file, write_new, DevError};

pub const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
pub const DEFAULT_BODY_CHARS: usize = 4000;
pub const MASK: &str = "***";
pub const DEFAULT_TIMEOUT_MS: u64 = 20_000;
pub const MAX_TIMEOUT_MS: u64 = 60_000;
pub const MAX_BODY_BYTES: usize = 50 * 1024 * 1024;
pub(super) const USER_AGENT: &str = concat!("OmniGet-DevTools/", env!("CARGO_PKG_VERSION"));
const MAX_REDIRECTS: usize = 10;
const DNS_TIMEOUT: Duration = Duration::from_secs(3);
const ENV_PREFIX: &str = "{{env.";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub body: Option<String>,
    pub timeout_ms: Option<u64>,
    pub max_body_chars: Option<usize>,
    pub save_body_to: Option<String>,
    pub parse_as: ParseAs,
    pub proxy: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParseAs {
    #[default]
    Auto,
    Json,
    Text,
    Base64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BodyPreview {
    pub preview: String,
    pub truncated: bool,
    pub total: usize,
    pub json: bool,
    pub binary: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parse_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Redirect {
    pub status: u16,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timing {
    pub total_ms: u64,
    pub first_byte_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EchoedRequest {
    pub method: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub redirects: Vec<Redirect>,
    pub final_url: String,
    pub timing: Timing,
    pub body: BodyPreview,
    pub body_bytes: usize,
    pub body_complete: bool,
    pub body_path: Option<String>,
    pub request: EchoedRequest,
    pub curl: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    pub untrusted: bool,
}

pub fn is_secret_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "authorization",
        "cookie",
        "api-key",
        "apikey",
        "token",
        "secret",
        "password",
    ]
    .iter()
    .any(|mark| name.contains(mark))
}

pub fn masked(headers: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    headers
        .iter()
        .map(|(name, value)| {
            let shown = if is_secret_header(name) { MASK } else { value };
            (name.clone(), shown.to_string())
        })
        .collect()
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

pub fn curl(
    method: &str,
    url: &str,
    headers: &BTreeMap<String, String>,
    body: Option<&str>,
) -> String {
    let mut out = format!("curl -X {method} {}", quoted(url));
    for (name, value) in masked(headers) {
        out.push_str(&format!(" -H {}", quoted(&format!("{name}: {value}"))));
    }
    if let Some(body) = body {
        out.push_str(&format!(" --data-raw {}", quoted(body)));
    }
    out
}

pub fn preview(bytes: &[u8], max_chars: usize) -> BodyPreview {
    preview_as(bytes, max_chars, ParseAs::Auto)
}

pub fn preview_as(bytes: &[u8], max_chars: usize, parse_as: ParseAs) -> BodyPreview {
    if parse_as == ParseAs::Base64 {
        use base64::Engine;
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
        let (preview, truncated, total) = cap_chars(&encoded, max_chars);
        return BodyPreview {
            preview,
            truncated,
            total,
            json: false,
            binary: true,
            parse_error: None,
        };
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return BodyPreview {
            preview: String::new(),
            truncated: !bytes.is_empty(),
            total: 0,
            json: false,
            binary: true,
            parse_error: None,
        };
    };
    let parsed = match parse_as {
        ParseAs::Text => None,
        _ => Some(serde_json::from_str::<serde_json::Value>(text)),
    };
    let (shown, json, parse_error) = match parsed {
        Some(Ok(value)) => (format!("{value:#}"), true, None),
        Some(Err(e)) if parse_as == ParseAs::Json => (text.to_string(), false, Some(e.to_string())),
        _ => (text.to_string(), false, None),
    };
    let (preview, truncated, total) = cap_chars(&shown, max_chars);
    BodyPreview {
        preview,
        truncated,
        total,
        json,
        binary: false,
        parse_error,
    }
}

pub fn expand_env(
    text: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
    used: &mut Vec<String>,
) -> Result<String, DevError> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(ENV_PREFIX) {
        let after = &rest[start + ENV_PREFIX.len()..];
        let Some(end) = after.find("}}") else { break };
        let name = &after[..end];
        let value = lookup(name).filter(|v| !v.is_empty()).ok_or_else(|| {
            DevError::InvalidInput(format!(
                "the environment variable {name} is not set for the OmniGet app"
            ))
        })?;
        out.push_str(&rest[..start]);
        out.push_str(&value);
        used.push(value);
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

pub fn scrub(text: &str, secrets: &[String]) -> String {
    secrets.iter().fold(text.to_string(), |shown, secret| {
        shown.replace(secret, MASK)
    })
}

pub fn checked_url(raw: &str) -> Result<url::Url, DevError> {
    let url = url::Url::parse(raw)
        .map_err(|e| DevError::InvalidInput(format!("invalid url \"{raw}\": {e}")))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(DevError::InvalidInput(format!(
            "only http and https URLs are supported, got \"{raw}\""
        )));
    }
    Ok(url)
}

pub fn checked(request: &HttpRequest) -> Result<(reqwest::Method, url::Url), DevError> {
    let method = request.method.to_ascii_uppercase();
    if !METHODS.contains(&method.as_str()) {
        return Err(DevError::InvalidInput(format!(
            "unknown method \"{}\"; use one of {}",
            request.method,
            METHODS.join(", ")
        )));
    }
    let method = reqwest::Method::from_bytes(method.as_bytes())
        .map_err(|e| DevError::InvalidInput(e.to_string()))?;
    Ok((method, checked_url(&request.url)?))
}

pub(super) fn network_error(error: reqwest::Error) -> DevError {
    let mut message = error.to_string();
    let mut source = std::error::Error::source(&error);
    while let Some(inner) = source {
        if let Some(denied @ DevError::Refused(_)) = inner.downcast_ref::<DevError>() {
            return denied.clone();
        }
        message = format!("{message}: {inner}");
        source = inner.source();
    }
    DevError::Network {
        message,
        timeout: error.is_timeout(),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum NetworkAccess {
    PublicOnly,
    /// Public addresses plus these exact ones.
    Listed(Arc<BTreeSet<SocketAddr>>),
    #[default]
    LocalAllowed,
}

impl NetworkAccess {
    fn lists(&self, ip: IpAddr, port: u16) -> bool {
        match self {
            Self::PublicOnly => false,
            Self::Listed(list) => list
                .iter()
                .any(|a| a.port() == port && a.ip().to_canonical() == ip.to_canonical()),
            Self::LocalAllowed => true,
        }
    }

    fn permits(&self, url: &url::Url) -> bool {
        let (true, Some(port)) = (
            matches!(url.scheme(), "http" | "https"),
            url.port_or_known_default(),
        ) else {
            return false;
        };
        let reaches = |ip: IpAddr| is_public(ip) || self.lists(ip, port);
        match url.host() {
            Some(url::Host::Ipv4(ip)) => reaches(ip.into()),
            Some(url::Host::Ipv6(ip)) => reaches(ip.into()),
            Some(url::Host::Domain(host)) => {
                let host = host.trim_end_matches('.');
                let this_computer =
                    host.is_empty() || host == "localhost" || host.ends_with(".localhost");
                !this_computer
                    || self.lists(Ipv4Addr::LOCALHOST.into(), port)
                    || self.lists(Ipv6Addr::LOCALHOST.into(), port)
            }
            None => false,
        }
    }

    /// The addresses of one DNS answer that may be connected to on every one of `ports`.
    pub fn admit(&self, found: &[SocketAddr], ports: &[u16]) -> Vec<SocketAddr> {
        if *self == Self::LocalAllowed || found.iter().all(|a| is_public(a.ip())) {
            return found.to_vec();
        }
        found
            .iter()
            .filter(|a| !ports.is_empty() && ports.iter().all(|port| self.lists(a.ip(), *port)))
            .copied()
            .collect()
    }

    /// Resolves the host of `url` and refuses it when nothing it answers with may be reached.
    pub async fn check(&self, url: &url::Url) -> Result<(), DevError> {
        if *self == Self::LocalAllowed {
            return Ok(());
        }
        let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default()) else {
            return Err(DevError::InvalidInput("the URL has no host or port".into()));
        };
        let failed = || DevError::Network {
            message: "DNS_FAILURE".into(),
            timeout: false,
        };
        let found: Vec<_> = tokio::time::timeout(
            DNS_TIMEOUT,
            tokio::net::lookup_host((host.trim_matches(['[', ']']), port)),
        )
        .await
        .map_err(|_| failed())?
        .map_err(|_| failed())?
        .collect();
        if self.admit(&found, &[port]).is_empty() {
            return Err(refused());
        }
        Ok(())
    }
}

fn proxy_address(raw: &str) -> Result<url::Url, DevError> {
    let invalid = || DevError::InvalidInput("the proxy cannot be used".into());
    let url = url::Url::parse(raw).map_err(|_| invalid())?;
    let port = url.port_or_known_default().unwrap_or(1080);
    let host = url.host_str().ok_or_else(invalid)?;
    // WHY: An http URL normalizes the host and keeps the port for the address checks.
    url::Url::parse(&format!("http://{host}:{port}/")).map_err(|_| invalid())
}

fn refused() -> DevError {
    DevError::Refused("LOCAL_NETWORK_NOT_GRANTED".into())
}

/// Ports asked for each host by one client. A DNS lookup carries no port, so the resolver reads
/// them from here.
type AskedPorts = Arc<Mutex<BTreeMap<String, BTreeSet<u16>>>>;

fn ask(asked: &AskedPorts, url: &url::Url) {
    if let (Some(host), Some(port), Ok(mut asked)) =
        (url.host_str(), url.port_or_known_default(), asked.lock())
    {
        asked
            .entry(host.to_ascii_lowercase())
            .or_default()
            .insert(port);
    }
}

struct GuardedResolver {
    access: NetworkAccess,
    asked: AskedPorts,
}

impl reqwest::dns::Resolve for GuardedResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let access = self.access.clone();
        let ports: Vec<u16> = self
            .asked
            .lock()
            .ok()
            .and_then(|asked| asked.get(&name.as_str().to_ascii_lowercase()).cloned())
            .unwrap_or_default()
            .into_iter()
            .collect();
        Box::pin(async move {
            let found: Vec<_> =
                tokio::time::timeout(DNS_TIMEOUT, tokio::net::lookup_host((name.as_str(), 0)))
                    .await??
                    .collect();
            let admitted = access.admit(&found, &ports);
            if admitted.is_empty() {
                return Err(refused().into());
            }
            Ok(Box::new(admitted.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

pub(super) async fn read_capped(
    response: &mut reqwest::Response,
    max_bytes: usize,
) -> Result<(Vec<u8>, bool), DevError> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        let room = max_bytes - bytes.len();
        if chunk.len() > room {
            bytes.extend_from_slice(&chunk[..room]);
            return Ok((bytes, false));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((bytes, true))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Route {
    pub proxy: Option<String>,
    pub direct: bool,
    pub pooled: bool,
}

impl Route {
    pub(super) fn client_builder(
        &self,
        target: &url::Url,
        access: NetworkAccess,
        hops: Option<Arc<Mutex<Vec<Redirect>>>>,
    ) -> Result<reqwest::ClientBuilder, DevError> {
        if !access.permits(target) {
            return Err(refused());
        }
        let asked = AskedPorts::default();
        ask(&asked, target);
        let guarded = |builder: reqwest::ClientBuilder| {
            builder.no_proxy().dns_resolver(Arc::new(GuardedResolver {
                access: access.clone(),
                asked: asked.clone(),
            }))
        };
        let builder = reqwest::Client::builder();
        let builder = match (&access, &self.proxy) {
            (NetworkAccess::LocalAllowed, _) => self.apply(builder)?,
            // WHY: A proxy may resolve the target independently of the checked resolver.
            (NetworkAccess::PublicOnly, Some(_)) => {
                return Err(DevError::Refused(
                    "LOCAL_NETWORK_NOT_GRANTED: proxy resolution is unavailable".into(),
                ));
            }
            (NetworkAccess::Listed(_), Some(proxy)) => {
                let proxy = proxy_address(proxy)?;
                if !access.permits(&proxy) {
                    return Err(refused());
                }
                ask(&asked, &proxy);
                self.apply(guarded(builder))?
            }
            (_, None) => guarded(builder),
        };
        Ok(
            builder.redirect(reqwest::redirect::Policy::custom(move |attempt| {
                if attempt.previous().len() >= MAX_REDIRECTS {
                    return attempt.error("too many redirects");
                }
                if !access.permits(attempt.url()) {
                    return attempt.error(refused());
                }
                ask(&asked, attempt.url());
                if let Some(mut hops) = hops.as_ref().and_then(|seen| seen.lock().ok()) {
                    hops.push(Redirect {
                        status: attempt.status().as_u16(),
                        url: attempt.url().to_string(),
                    });
                }
                attempt.follow()
            })),
        )
    }

    pub(super) fn label(&self) -> Option<String> {
        self.proxy.as_deref().map(|proxy| {
            if self.pooled {
                omniget_core::core::proxy_pool::id_of(proxy)
            } else {
                "settings".to_string()
            }
        })
    }

    pub(super) fn apply(
        &self,
        builder: reqwest::ClientBuilder,
    ) -> Result<reqwest::ClientBuilder, DevError> {
        match &self.proxy {
            Some(proxy) => reqwest::Proxy::all(proxy)
                .map(|route| builder.proxy(route))
                .map_err(|e| DevError::InvalidInput(format!("the proxy cannot be used: {e}"))),
            None if self.direct => Ok(builder.no_proxy()),
            None => Ok(builder),
        }
    }

    pub(super) fn report(&self, ok: bool) {
        if let (true, Some(proxy)) = (self.pooled, &self.proxy) {
            omniget_core::core::proxy_pool::report(proxy, ok);
        }
    }
}

pub(super) fn route(choice: Option<&str>, target: &url::Url) -> Result<Route, DevError> {
    use omniget_core::core::{http_client, proxy_pool};
    match choice.map(str::trim).filter(|c| !c.is_empty()) {
        Some("direct") => Ok(Route {
            direct: true,
            ..Route::default()
        }),
        None | Some("auto") => {
            if http_client::is_local_target(target) {
                return Ok(Route::default());
            }
            let pooled = http_client::pool_in_use();
            Ok(Route {
                proxy: http_client::proxy_url(),
                direct: false,
                pooled,
            })
        }
        Some(id) => match proxy_pool::pick_id(id) {
            Some(proxy) => Ok(Route {
                proxy: Some(proxy),
                direct: false,
                pooled: true,
            }),
            None => Err(DevError::InvalidInput(format!(
                "no proxy has the id \"{id}\"; proxy takes auto, direct or an id from dev_proxy op=status"
            ))),
        },
    }
}

pub async fn send(original: HttpRequest) -> Result<HttpResponse, DevError> {
    let env = |name: &str| std::env::var(name).ok();
    let mut secrets = Vec::new();
    let mut request = original.clone();
    request.url = expand_env(&original.url, &env, &mut secrets)?;
    for value in request.headers.values_mut() {
        *value = expand_env(value, &env, &mut secrets)?;
    }
    if let Some(body) = &original.body {
        request.body = Some(expand_env(body, &env, &mut secrets)?);
    }
    execute(&original, &request, &secrets, NetworkAccess::LocalAllowed).await
}

pub async fn send_literal(
    request: HttpRequest,
    access: NetworkAccess,
) -> Result<HttpResponse, DevError> {
    let has_reference = |s: &str| {
        s.split_once(ENV_PREFIX)
            .is_some_and(|(_, tail)| tail.contains("}}"))
    };
    if has_reference(&request.url)
        || request.headers.values().any(|value| has_reference(value))
        || request.body.as_deref().is_some_and(has_reference)
    {
        return Err(DevError::InvalidInput(
            "environment references are disabled for this request".into(),
        ));
    }
    execute(&request, &request, &[], access).await
}

async fn execute(
    original: &HttpRequest,
    request: &HttpRequest,
    secrets: &[String],
    access: NetworkAccess,
) -> Result<HttpResponse, DevError> {
    let (method, url) = checked(request)?;
    let shown_url =
        checked_url(&original.url).map_or_else(|_| original.url.clone(), |u| u.to_string());
    let timeout = request
        .timeout_ms
        .map_or(DEFAULT_TIMEOUT_MS, |ms| ms.min(MAX_TIMEOUT_MS));
    let hops: Arc<Mutex<Vec<Redirect>>> = Arc::default();
    let route = route(request.proxy.as_deref(), &url)?;
    let client = route
        .client_builder(&url, access, Some(hops.clone()))?
        .timeout(Duration::from_millis(timeout))
        .user_agent(USER_AGENT)
        .build()
        .map_err(network_error)?;
    let mut builder = client.request(method.clone(), url.clone());
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    if let Some(body) = &request.body {
        builder = builder.body(body.clone());
    }
    let started = Instant::now();
    let sent = builder.send().await;
    route.report(sent.is_ok());
    let mut response = sent.map_err(network_error)?;
    let first_byte_ms = started.elapsed().as_millis() as u64;
    let status = response.status().as_u16();
    let final_url = response.url().to_string();
    let mut headers: BTreeMap<String, String> = BTreeMap::new();
    for (name, value) in response.headers() {
        let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
        headers
            .entry(name.to_string())
            .and_modify(|joined| *joined = format!("{joined}, {value}"))
            .or_insert(value);
    }
    let (bytes, body_complete) = read_capped(&mut response, MAX_BODY_BYTES).await?;
    let total_ms = started.elapsed().as_millis() as u64;
    let mut body = preview_as(
        &bytes,
        request.max_body_chars.unwrap_or(DEFAULT_BODY_CHARS),
        request.parse_as,
    );
    body.preview = scrub(&body.preview, secrets);
    let body_path = match &request.save_body_to {
        Some(path) => Some(PathBuf::from(path)),
        None if body.truncated => Some(output_file("http-body", "bin")),
        None => None,
    };
    if let Some(path) = &body_path {
        write_new(path, &bytes)?;
    }
    let redirects = hops
        .lock()
        .map(|hops| hops.clone())
        .unwrap_or_default()
        .into_iter()
        .map(|hop| Redirect {
            status: hop.status,
            url: scrub(&hop.url, secrets),
        })
        .collect();
    Ok(HttpResponse {
        status,
        headers: masked(&headers),
        redirects,
        final_url: scrub(&final_url, secrets),
        timing: Timing {
            total_ms,
            first_byte_ms,
        },
        body,
        body_bytes: bytes.len(),
        body_complete,
        body_path: body_path.map(|path| path.to_string_lossy().into_owned()),
        curl: curl(
            method.as_str(),
            &shown_url,
            &original.headers,
            original.body.as_deref(),
        ),
        request: EchoedRequest {
            method: method.to_string(),
            url: shown_url,
            headers: masked(&original.headers),
        },
        proxy: route.label(),
        untrusted: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn public_requests_check_initial_and_redirect_targets_with_the_same_policy() {
        let allowed = NetworkAccess::PublicOnly;
        let external = checked_url("https://docs.example/").unwrap();
        let local = checked_url("http://localhost/").unwrap();
        let literal = checked_url("http://[::1]/").unwrap();
        assert!(allowed.permits(&external));
        assert!(!allowed.permits(&local));
        assert!(!allowed.permits(&literal));
        assert!(NetworkAccess::LocalAllowed.permits(&local));
        assert!(NetworkAccess::LocalAllowed.permits(&literal));
        assert!(!allowed.permits(&url::Url::parse("file:///example").unwrap()));
    }

    #[tokio::test]
    async fn a_redirect_to_this_computer_is_refused_before_it_connects() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let reached = Arc::new(AtomicUsize::new(0));
        let seen = reached.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut buffer = [0u8; 2048];
                let read = socket.read(&mut buffer).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]).into_owned();
                let answer = if request.starts_with("GET /start") {
                    let target = if request.contains("by-name") {
                        format!("http://localhost:{}/secret", address.port())
                    } else {
                        format!("http://{address}/secret")
                    };
                    format!("HTTP/1.1 302 Found\r\nLocation: {target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                } else {
                    seen.fetch_add(1, Ordering::SeqCst);
                    "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nsecret".into()
                };
                let _ = socket.write_all(answer.as_bytes()).await;
            }
        });
        // The override stands in for a public site: only the redirect target is local.
        let get = |access, query: &'static str| async move {
            let url = checked_url(&format!(
                "http://docs.example:{}/start?{query}",
                address.port()
            ))
            .unwrap();
            let route = Route {
                direct: true,
                ..Route::default()
            };
            route
                .client_builder(&url, access, None)
                .unwrap()
                .resolve("docs.example", address)
                .build()
                .unwrap()
                .get(url)
                .send()
                .await
                .map_err(network_error)
        };
        for query in ["by-ip", "by-name"] {
            for access in [NetworkAccess::PublicOnly, listed(&["127.0.0.1:1"])] {
                let refused = get(access, query).await.unwrap_err();
                assert!(matches!(refused, DevError::Refused(_)), "{refused:?}");
            }
        }
        assert_eq!(reached.load(Ordering::SeqCst), 0);
        let allowed = get(NetworkAccess::LocalAllowed, "by-ip").await.unwrap();
        assert_eq!(allowed.text().await.unwrap(), "secret");
        assert_eq!(reached.load(Ordering::SeqCst), 1);
        for query in ["by-ip", "by-name"] {
            let listed = get(listed(&[&address.to_string()]), query).await.unwrap();
            assert_eq!(listed.text().await.unwrap(), "secret");
        }
        assert_eq!(reached.load(Ordering::SeqCst), 3);
    }

    fn listed(addresses: &[&str]) -> NetworkAccess {
        NetworkAccess::Listed(Arc::new(
            addresses.iter().map(|a| a.parse().unwrap()).collect(),
        ))
    }

    #[test]
    fn a_list_opens_only_its_own_addresses_and_ports() {
        let access = listed(&["192.168.0.5:8080"]);
        let permits = |raw: &str| access.permits(&checked_url(raw).unwrap());
        assert!(permits("http://192.168.0.5:8080/a"));
        assert!(permits("http://8.8.8.8/"));
        for raw in [
            "http://192.168.0.5/",
            "http://192.168.0.5:8081/",
            "http://192.168.0.6:8080/",
            "http://127.0.0.1:8080/",
            "http://[::1]:8080/",
            "http://localhost:8080/",
            "http://app.localhost:8080/",
        ] {
            assert!(!permits(raw), "{raw}");
        }
        let here = listed(&["127.0.0.1:3000"]);
        assert!(here.permits(&checked_url("http://localhost:3000/").unwrap()));
        assert!(!here.permits(&checked_url("http://localhost:3001/").unwrap()));
        let at = |raw: &str| raw.parse::<SocketAddr>().unwrap();
        let answer = [at("192.168.0.5:0"), at("192.168.0.6:0")];
        assert_eq!(access.admit(&answer, &[8080]), [answer[0]]);
        assert!(access.admit(&answer, &[80]).is_empty());
        assert!(access.admit(&answer, &[8080, 80]).is_empty());
        assert!(access.admit(&answer, &[]).is_empty());
        let mapped = [at("[::ffff:192.168.0.5]:0")];
        assert_eq!(access.admit(&mapped, &[8080]), mapped);
    }

    #[test]
    fn a_listed_connection_uses_a_public_or_listed_proxy() {
        let url = checked_url("https://docs.example/").unwrap();
        let through = |proxy: &str, access| {
            Route {
                proxy: Some(proxy.into()),
                ..Route::default()
            }
            .client_builder(&url, access, None)
            .is_ok()
        };
        assert!(through("http://8.8.8.8:3128", listed(&[])));
        assert!(through(
            "socks5://127.0.0.1:7890",
            listed(&["127.0.0.1:7890"])
        ));
        assert!(!through(
            "socks5://127.0.0.1:7890",
            listed(&["127.0.0.1:80"])
        ));
    }

    #[tokio::test]
    async fn the_first_check_follows_the_same_list() {
        let local = checked_url("http://localhost:8123/").unwrap();
        for access in [NetworkAccess::PublicOnly, listed(&["127.0.0.1:80"])] {
            assert!(matches!(
                access.check(&local).await,
                Err(DevError::Refused(_))
            ));
        }
        let open = listed(&["127.0.0.1:8123", "[::1]:8123"]);
        assert_eq!(open.check(&local).await, Ok(()));
    }

    #[test]
    fn public_resolution_rejects_empty_private_and_mixed_results() {
        let public = std::net::SocketAddr::from(([8, 8, 8, 8], 0));
        let private = std::net::SocketAddr::from(([192, 168, 1, 1], 0));
        let admitted = |found: &[SocketAddr]| NetworkAccess::PublicOnly.admit(found, &[443]);
        assert!(admitted(&[]).is_empty());
        assert!(admitted(&[private]).is_empty());
        assert!(admitted(&[public, private]).is_empty());
        assert_eq!(admitted(&[public]), [public]);
    }

    #[test]
    fn public_requests_do_not_delegate_resolution_to_a_proxy() {
        let route = Route {
            proxy: Some("proxy".into()),
            ..Route::default()
        };
        let url = checked_url("https://docs.example/").unwrap();
        assert!(matches!(
            route.client_builder(&url, NetworkAccess::PublicOnly, None),
            Err(DevError::Refused(_))
        ));
    }

    fn headers(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn credential_headers_are_masked_and_the_rest_is_kept() {
        let out = masked(&headers(&[
            ("Authorization", "Bearer abc"),
            ("Cookie", "sid=1"),
            ("X-Api-Key", "k"),
            ("Set-Cookie", "sid=2"),
            ("X-Auth-Token", "t"),
            ("Accept", "application/json"),
        ]));
        assert_eq!(out["Authorization"], MASK);
        assert_eq!(out["Cookie"], MASK);
        assert_eq!(out["X-Api-Key"], MASK);
        assert_eq!(out["Set-Cookie"], MASK);
        assert_eq!(out["X-Auth-Token"], MASK);
        assert_eq!(out["Accept"], "application/json");
    }

    #[test]
    fn curl_export_quotes_for_the_shell_and_never_shows_a_credential() {
        let text = curl(
            "POST",
            "https://api.test/v1?q=it's",
            &headers(&[
                ("Authorization", "Bearer abc"),
                ("Content-Type", "application/json"),
            ]),
            Some("{\"a\":\"it's\"}"),
        );
        assert_eq!(
            text,
            "curl -X POST 'https://api.test/v1?q=it'\\''s' -H 'Authorization: ***' -H 'Content-Type: application/json' --data-raw '{\"a\":\"it'\\''s\"}'"
        );
        assert_eq!(
            curl("GET", "https://a.test/", &BTreeMap::new(), None),
            "curl -X GET 'https://a.test/'"
        );
    }

    #[test]
    fn a_json_body_is_pretty_printed_then_capped() {
        let out = preview(b"{\"a\":[1,2]}", 100);
        assert_eq!(out.preview, "{\n  \"a\": [\n    1,\n    2\n  ]\n}");
        assert!(out.json && !out.truncated && !out.binary);
        let out = preview(b"{\"a\":[1,2]}", 5);
        assert_eq!(out.preview, "{\n  \"");
        assert!(out.truncated);
        assert_eq!(out.total, 29);
    }

    #[test]
    fn text_is_kept_as_is_and_binary_is_not_previewed() {
        let out = preview("olá mundo".as_bytes(), 3);
        assert_eq!(out.preview, "olá");
        assert!(out.truncated && !out.json);
        assert_eq!(out.total, 9);
        let out = preview(&[0xff, 0xd8, 0x00, 0x10], 100);
        assert!(out.binary);
        assert_eq!(out.preview, "");
    }

    #[test]
    fn env_references_are_filled_in_and_a_missing_one_is_named() {
        let env = |name: &str| (name == "API_KEY").then(|| "s3cret".to_string());
        let mut used = Vec::new();
        assert_eq!(
            expand_env("Bearer {{env.API_KEY}}", &env, &mut used).unwrap(),
            "Bearer s3cret"
        );
        assert_eq!(used, vec!["s3cret".to_string()]);
        assert_eq!(
            expand_env("plain {{ text }}", &env, &mut used).unwrap(),
            "plain {{ text }}"
        );
        let missing = expand_env("{{env.NOPE}}", &env, &mut used).unwrap_err();
        assert!(missing.to_string().contains("NOPE"));
    }

    #[test]
    fn a_secret_that_came_from_the_environment_is_scrubbed_from_what_is_shown() {
        let secrets = vec!["s3cret".to_string()];
        assert_eq!(
            scrub("https://a.test/?k=s3cret&x=1", &secrets),
            "https://a.test/?k=***&x=1"
        );
        assert_eq!(scrub("nothing here", &secrets), "nothing here");
    }

    #[test]
    fn the_body_can_be_forced_to_text_json_or_base64() {
        let json = br#"{"a":1}"#;
        let as_text = preview_as(json, 100, ParseAs::Text);
        assert_eq!(as_text.preview, r#"{"a":1}"#);
        assert!(!as_text.json);
        let forced = preview_as(b"not json", 100, ParseAs::Json);
        assert!(!forced.json);
        assert!(forced.parse_error.is_some());
        assert_eq!(forced.preview, "not json");
        let b64 = preview_as(&[0xff, 0x00, 0x01], 100, ParseAs::Base64);
        assert_eq!(b64.preview, "/wAB");
        assert!(b64.binary);
        assert!(!b64.truncated);
        let auto = preview_as(json, 100, ParseAs::Auto);
        assert!(auto.json);
        assert_eq!(auto.parse_error, None);
    }

    #[test]
    fn only_http_urls_and_known_methods_are_sent() {
        let request = |method: &str, url: &str| HttpRequest {
            method: method.into(),
            url: url.into(),
            ..Default::default()
        };
        assert!(checked(&request("get", "https://example.com")).is_ok());
        assert!(matches!(
            checked(&request("GET", "file:///etc/passwd")),
            Err(DevError::InvalidInput(_))
        ));
        assert!(matches!(
            checked(&request("BREW", "https://example.com")),
            Err(DevError::InvalidInput(_))
        ));
        assert!(matches!(
            checked(&request("GET", "not a url")),
            Err(DevError::InvalidInput(_))
        ));
    }

    async fn serve(responses: Vec<String>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let handle = tokio::spawn(async move {
            let mut seen = Vec::new();
            for response in responses {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buffer = vec![0u8; 8192];
                let read = socket.read(&mut buffer).await.unwrap();
                seen.push(String::from_utf8_lossy(&buffer[..read]).to_string());
                socket.write_all(response.as_bytes()).await.unwrap();
                socket.shutdown().await.ok();
            }
            seen
        });
        (base, handle)
    }

    #[tokio::test]
    async fn a_loopback_request_reports_redirects_timing_and_a_masked_echo() {
        let body = "{\"ok\":true,\"items\":[1,2,3]}";
        let (base, server) = serve(vec![
            "HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: sid=secret\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        ])
        .await;
        let dir = tempfile::tempdir().unwrap();
        let saved = dir.path().join("body.json");
        let out = send(HttpRequest {
            method: "GET".into(),
            url: format!("{base}/start"),
            headers: headers(&[("Authorization", "Bearer abc")]),
            max_body_chars: Some(12),
            save_body_to: Some(saved.to_string_lossy().into_owned()),
            ..Default::default()
        })
        .await
        .unwrap();
        let seen = server.await.unwrap();
        assert!(seen[0].to_lowercase().contains("authorization: bearer abc"));
        assert_eq!(out.status, 200);
        assert_eq!(
            out.redirects,
            vec![Redirect {
                status: 302,
                url: format!("{base}/final")
            }]
        );
        assert_eq!(out.final_url, format!("{base}/final"));
        assert!(out.body.json && out.body.truncated);
        assert_eq!(out.body.preview.chars().count(), 12);
        assert_eq!(out.body_bytes, body.len());
        assert!(out.body_complete);
        assert_eq!(out.headers["set-cookie"], MASK);
        assert_eq!(out.request.headers["Authorization"], MASK);
        assert!(out.curl.contains("-H 'Authorization: ***'"));
        assert!(out.timing.total_ms >= out.timing.first_byte_ms);
        assert!(out.untrusted);
        assert_eq!(out.body_path.as_deref(), saved.to_str());
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), body);
    }

    #[tokio::test]
    async fn a_truncated_body_is_saved_to_a_new_file_even_when_no_path_was_given() {
        let body = "x".repeat(300);
        let (base, server) = serve(vec![format!(
            "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 300\r\nConnection: close\r\n\r\n{body}"
        )])
        .await;
        let out = send(HttpRequest {
            method: "POST".into(),
            url: base,
            body: Some("payload".into()),
            max_body_chars: Some(10),
            ..Default::default()
        })
        .await
        .unwrap();
        let seen = server.await.unwrap();
        assert!(seen[0].ends_with("payload"));
        assert_eq!(out.status, 500);
        let path = out.body_path.unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), body);
        std::fs::remove_file(path).ok();
    }

    #[tokio::test]
    async fn a_refused_connection_is_a_retryable_network_error() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let error = send(HttpRequest {
            method: "GET".into(),
            url,
            ..Default::default()
        })
        .await
        .unwrap_err();
        assert!(matches!(error, DevError::Network { timeout: false, .. }));
        assert!(error.retryable());
    }

    #[tokio::test]
    #[ignore = "network: run by hand with --ignored"]
    async fn example_com_answers_over_the_real_network() {
        let out = send(HttpRequest {
            method: "GET".into(),
            url: "https://example.com".into(),
            ..Default::default()
        })
        .await
        .unwrap();
        assert_eq!(out.status, 200);
        assert!(out.body.preview.contains("Example Domain"));
    }
}
