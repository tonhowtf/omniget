use anyhow::anyhow;
use reqwest::header::HeaderMap;
use url::Url;

pub async fn resolve_redirect(client: &reqwest::Client, url: &str) -> anyhow::Result<String> {
    let response = client.get(url).send().await?;

    let final_url = response.url().to_string();

    if final_url == url {
        return Err(anyhow!("No redirect found for {}", url));
    }

    Ok(final_url)
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RedirectError {
    #[error("bad redirect url: {0}")]
    BadUrl(String),
    #[error("https downgrade rejected: {0}")]
    Downgrade(String),
    #[error("redirect target disallowed: {0}")]
    DisallowedHost(String),
    #[error("exceeded max redirect hops ({0})")]
    TooManyHops(usize),
    #[error("{0}")]
    Http(String),
}

const CROSS_ORIGIN_ALLOWLIST: &[&str] = &[
    "referer",
    "origin",
    "user-agent",
    "accept",
    "accept-language",
    "range",
];

pub fn is_private_host(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Ipv4(ip)) => !crate::core::egress::is_public(ip.into()),
        Some(url::Host::Ipv6(ip)) => !crate::core::egress::is_public(ip.into()),
        Some(url::Host::Domain(host)) => {
            let host = host.trim_end_matches('.');
            host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local")
        }
        None => true,
    }
}

pub fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme().eq_ignore_ascii_case(b.scheme())
        && a.host_str()
            .zip(b.host_str())
            .is_some_and(|(x, y)| x.eq_ignore_ascii_case(y))
        && a.port_or_known_default() == b.port_or_known_default()
}

pub fn filter_cross_origin_headers(headers: &HeaderMap) -> HeaderMap {
    let mut out = HeaderMap::new();
    for (name, value) in headers {
        if CROSS_ORIGIN_ALLOWLIST.contains(&name.as_str()) {
            out.append(name.clone(), value.clone());
        }
    }
    out
}

pub fn has_sensitive_headers(headers: &HeaderMap) -> bool {
    headers
        .keys()
        .any(|name| !CROSS_ORIGIN_ALLOWLIST.contains(&name.as_str()))
}

pub async fn send_confined<F>(
    client: &reqwest::Client,
    mut method: reqwest::Method,
    start_url: &str,
    mut headers: HeaderMap,
    mut body: Option<Vec<u8>>,
    max_hops: usize,
    validate_hop: F,
) -> Result<reqwest::Response, RedirectError>
where
    F: Fn(&Url) -> Result<(), String>,
{
    let mut current = Url::parse(start_url).map_err(|e| RedirectError::BadUrl(e.to_string()))?;
    if !matches!(current.scheme(), "http" | "https")
        || !current.username().is_empty()
        || current.password().is_some()
    {
        return Err(RedirectError::DisallowedHost(format!(
            "unsupported scheme: {}",
            current.scheme()
        )));
    }
    validate_hop(&current).map_err(RedirectError::DisallowedHost)?;

    for hop in 0..=max_hops {
        let mut req = client.request(method.clone(), current.clone());
        req = req.headers(headers.clone());
        if let Some(ref payload) = body {
            req = req.body(payload.clone());
        }
        let resp = req
            .send()
            .await
            .map_err(|e| RedirectError::Http(crate::core::errors::full_chain(&e.without_url())))?;
        let status = resp.status();
        if !matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) {
            return Ok(resp);
        }
        let Some(loc) = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
        else {
            return Ok(resp);
        };
        if hop == max_hops {
            return Err(RedirectError::TooManyHops(max_hops));
        }
        let next = current
            .join(loc)
            .map_err(|e| RedirectError::BadUrl(e.to_string()))?;
        if !matches!(next.scheme(), "http" | "https")
            || !next.username().is_empty()
            || next.password().is_some()
        {
            return Err(RedirectError::DisallowedHost(format!(
                "unsupported redirect scheme: {}",
                next.scheme()
            )));
        }
        if current.scheme() == "https" && next.scheme() == "http" {
            return Err(RedirectError::Downgrade(
                next.origin().ascii_serialization(),
            ));
        }
        validate_hop(&next).map_err(RedirectError::DisallowedHost)?;
        if (status.as_u16() == 303 && method != reqwest::Method::HEAD)
            || (matches!(status.as_u16(), 301 | 302) && method == reqwest::Method::POST)
        {
            method = reqwest::Method::GET;
            body = None;
            headers.remove(reqwest::header::CONTENT_LENGTH);
            headers.remove(reqwest::header::CONTENT_TYPE);
            headers.remove(reqwest::header::TRANSFER_ENCODING);
        }
        if !same_origin(&current, &next) {
            if body.is_some() || !matches!(method, reqwest::Method::GET | reqwest::Method::HEAD) {
                return Err(RedirectError::DisallowedHost(
                    "cannot replay a request across origins".into(),
                ));
            }
            headers = filter_cross_origin_headers(&headers);
        }
        current = next;
    }
    Err(RedirectError::TooManyHops(max_hops))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::http_fetcher::test_server::{spawn, Reply};
    use reqwest::header::{HeaderName, HeaderValue};

    fn client() -> reqwest::Client {
        reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .unwrap()
    }

    #[test]
    fn cross_origin_filter_strips_custom_auth_and_if_range_but_keeps_range() {
        let mut h = HeaderMap::new();
        h.insert(
            HeaderName::from_static("x-udemy-authorization"),
            HeaderValue::from_static("Bearer secret"),
        );
        h.insert(
            HeaderName::from_static("authorization"),
            HeaderValue::from_static("Bearer secret"),
        );
        h.insert(
            HeaderName::from_static("cookie"),
            HeaderValue::from_static("sid=1"),
        );
        h.insert(
            HeaderName::from_static("if-range"),
            HeaderValue::from_static("\"etag-1\""),
        );
        h.insert(
            HeaderName::from_static("range"),
            HeaderValue::from_static("bytes=0-1023"),
        );
        h.insert(
            HeaderName::from_static("user-agent"),
            HeaderValue::from_static("OmniGet"),
        );
        let filtered = filter_cross_origin_headers(&h);
        assert!(!filtered.contains_key("x-udemy-authorization"));
        assert!(!filtered.contains_key("authorization"));
        assert!(!filtered.contains_key("cookie"));
        assert!(!filtered.contains_key("if-range"));
        assert_eq!(filtered.get("range").unwrap(), "bytes=0-1023");
        assert_eq!(filtered.get("user-agent").unwrap(), "OmniGet");
    }

    #[tokio::test]
    async fn sensitive_headers_never_cross_origins() {
        let (target, log) = spawn(|_, _| Reply::new(200, Vec::new())).await;
        let (source, _) =
            spawn(move |_, _| Reply::new(302, Vec::new()).header("Location", &target)).await;
        let mut h = HeaderMap::new();
        h.insert("x-udemy-authorization", HeaderValue::from_static("private"));
        h.insert("range", HeaderValue::from_static("bytes=0-1"));
        send_confined(&client(), reqwest::Method::GET, &source, h, None, 3, |_| {
            Ok(())
        })
        .await
        .unwrap();
        let log = log.lock().unwrap();
        assert_eq!(log[0].header("range"), Some("bytes=0-1"));
        assert!(log[0].header("x-udemy-authorization").is_none());
    }

    #[tokio::test]
    async fn disallowed_hop_and_cross_origin_body_are_rejected_before_sending() {
        let (target, log) = spawn(|_, _| Reply::new(200, Vec::new())).await;
        let (source, _) =
            spawn(move |_, _| Reply::new(307, Vec::new()).header("Location", &target)).await;
        let start = Url::parse(&source).unwrap();
        let err = send_confined(
            &client(),
            reqwest::Method::HEAD,
            &source,
            HeaderMap::new(),
            None,
            5,
            |url| {
                if !same_origin(&start, url) {
                    return Err("unexpected host".into());
                }
                Ok(())
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, RedirectError::DisallowedHost(_)));
        let err = send_confined(
            &client(),
            reqwest::Method::POST,
            &source,
            HeaderMap::new(),
            Some(b"private".to_vec()),
            5,
            |_| Ok(()),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, RedirectError::DisallowedHost(_)));
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn is_private_host_rejects_ipv4_mapped_ipv6_link_local_cgnat_and_local() {
        for raw in [
            "http://[::ffff:127.0.0.1]:47720/mcp",
            "http://[::ffff:169.254.169.254]/latest",
            "http://[fe80::1]/admin",
            "http://100.64.0.1/internal",
            "http://printer.local/",
            "http://127.0.0.1:47720/",
        ] {
            let u = Url::parse(raw).unwrap();
            assert!(is_private_host(&u), "expected private: {raw}");
        }
        assert!(!is_private_host(
            &Url::parse("https://example.com/").unwrap()
        ));
    }

    #[tokio::test]
    async fn exceeding_max_hops_and_bad_start_scheme_fail() {
        let (source, _) =
            spawn(|_, _| Reply::new(302, Vec::new()).header("Location", "/loop")).await;
        let err = send_confined(
            &client(),
            reqwest::Method::GET,
            &source,
            HeaderMap::new(),
            None,
            1,
            |_| Ok(()),
        )
        .await
        .unwrap_err();
        assert_eq!(err, RedirectError::TooManyHops(1));
        let err = send_confined(
            &client(),
            reqwest::Method::GET,
            "file:///invalid",
            HeaderMap::new(),
            None,
            2,
            |_| Ok(()),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, RedirectError::DisallowedHost(_)));
    }

    #[tokio::test]
    async fn see_other_drops_post_body_and_preserves_head() {
        let (source, log) = spawn(|_, req| {
            if req.path == "/after" {
                Reply::new(200, Vec::new())
            } else {
                Reply::new(303, Vec::new()).header("Location", "/after")
            }
        })
        .await;
        let mut h = HeaderMap::new();
        h.insert(
            reqwest::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        send_confined(
            &client(),
            reqwest::Method::POST,
            &source,
            h,
            Some(b"{}".to_vec()),
            3,
            |_| Ok(()),
        )
        .await
        .unwrap();
        send_confined(
            &client(),
            reqwest::Method::HEAD,
            &source,
            HeaderMap::new(),
            None,
            3,
            |_| Ok(()),
        )
        .await
        .unwrap();
        let log = log.lock().unwrap();
        assert_eq!(log[1].method, "GET");
        assert!(log[1].header("content-type").is_none());
        assert!(log[1].header("content-length").is_none());
        assert_eq!(log[3].method, "HEAD");
    }
}
