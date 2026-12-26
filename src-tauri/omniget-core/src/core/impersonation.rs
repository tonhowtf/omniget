use crate::core::process::HideWindow;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

const CHROME_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";

const IMPERSONATE_CURL_NAMES: &[&str] = &[
    "curl-impersonate-chrome",
    "curl_chrome116",
    "curl_chrome110",
    "curl-impersonate-ff",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ImpersonateTarget {
    pub client: String,
    pub os: Option<String>,
}

impl ImpersonateTarget {
    pub fn as_flag_value(&self) -> String {
        match &self.os {
            Some(os) => format!("{}:{}", self.client, os),
            None => self.client.clone(),
        }
    }
}

pub fn parse_targets(stdout: &str) -> Vec<ImpersonateTarget> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter(|l| !l.starts_with('['))
        .filter(|l| !l.starts_with('-'))
        .filter(|l| !l.starts_with("Client"))
        .filter(|l| !l.contains("(unavailable)"))
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let client = cols.next()?.to_string();
            let os = cols.next().map(|s| s.to_string()).filter(|s| s != "-");
            Some(ImpersonateTarget { client, os })
        })
        .collect()
}

pub fn pick_ytdlp(
    onedir: Option<std::path::PathBuf>,
    zipapp: Option<std::path::PathBuf>,
    onefile: Option<std::path::PathBuf>,
    zipapp_impersonates: bool,
) -> Option<std::path::PathBuf> {
    if onedir.is_some() {
        return onedir;
    }
    match (zipapp, onefile) {
        (Some(zip), Some(_)) if zipapp_impersonates => Some(zip),
        (_, Some(onefile)) => Some(onefile),
        (zip, None) => zip,
    }
}

pub fn strip_default_user_agent(args: &mut Vec<String>, default_ua: &str) {
    if !args.iter().any(|a| a == "--impersonate") {
        return;
    }
    let mut i = 0;
    while i + 1 < args.len() {
        if args[i] == "--user-agent" && args[i + 1] == default_ua {
            args.drain(i..i + 2);
        } else {
            i += 1;
        }
    }
}

pub fn stderr_indicates_fingerprint_block(stderr_lower: &str) -> bool {
    const SIGNS: &[&str] = &[
        "unable to handshake",
        "ssl: sslv3_alert_handshake_failure",
        "the read operation timed out",
        "cloudflare",
        "just a moment...",
        "enable javascript and cookies to continue",
        "http error 403: forbidden",
    ];
    SIGNS.iter().any(|s| stderr_lower.contains(s))
}

pub fn preferred_target(targets: &[ImpersonateTarget]) -> Option<&ImpersonateTarget> {
    let desktop_chrome = targets.iter().find(|t| {
        t.client.starts_with("Chrome")
            && t.os
                .as_deref()
                .is_some_and(|os| !os.starts_with("Android") && !os.starts_with("Ios"))
    });
    desktop_chrome
        .or_else(|| targets.iter().find(|t| t.client.starts_with("Chrome")))
        .or_else(|| targets.first())
}

pub fn apply_browser_defaults(headers: Option<HeaderMap>, url: &str) -> HeaderMap {
    let mut map = headers.unwrap_or_default();
    let defaults: &[(&str, &str)] = &[
        ("user-agent", CHROME_UA),
        ("accept", "*/*"),
        ("accept-language", "en-US,en;q=0.9"),
        (
            "sec-ch-ua",
            "\"Chromium\";v=\"134\", \"Not:A-Brand\";v=\"24\", \"Google Chrome\";v=\"134\"",
        ),
        ("sec-ch-ua-mobile", "?0"),
        ("sec-ch-ua-platform", "\"Windows\""),
        ("sec-fetch-dest", "empty"),
        ("sec-fetch-mode", "cors"),
        ("sec-fetch-site", "cross-site"),
    ];
    for &(name, val) in defaults {
        if let (Ok(hn), Ok(hv)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(val),
        ) {
            if !map.contains_key(&hn) {
                map.insert(hn, hv);
            }
        }
    }
    if !map.contains_key(reqwest::header::REFERER) {
        if let Ok(parsed) = url::Url::parse(url) {
            if let Some(host) = parsed.host_str() {
                let origin = format!("{}://{}/", parsed.scheme(), host);
                if let Ok(hv) = HeaderValue::from_str(&origin) {
                    map.insert(reqwest::header::REFERER, hv);
                }
            }
        }
    }
    map
}

pub fn find_impersonate_curl() -> Option<PathBuf> {
    let bin_dir = crate::core::paths::app_data_dir().map(|d| d.join("bin"));
    let path_env = std::env::var_os("PATH");
    for &name in IMPERSONATE_CURL_NAMES {
        #[cfg(windows)]
        let file_name = format!("{name}.exe");
        #[cfg(not(windows))]
        let file_name = name.to_string();

        if let Some(ref dir) = bin_dir {
            let candidate = dir.join(&file_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        if let Some(ref paths) = path_env {
            for dir in std::env::split_paths(paths) {
                let candidate = dir.join(&file_name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

pub fn curl_supports_http3(bin: &Path) -> bool {
    let Ok(out) = std::process::Command::new(bin)
        .hide_window()
        .arg("--version")
        .output()
    else {
        return false;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    text.contains("HTTP3") || text.contains("http3")
}

pub async fn download_with_curl_impersonate(
    bin: &Path,
    url: &str,
    output: &Path,
    headers: Option<&HeaderMap>,
    proxy: Option<&str>,
    cancel: Option<&CancellationToken>,
) -> Result<u64> {
    if let Some(parent) = output.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let part = PathBuf::from(format!("{}.part", output.display()));
    let mut cmd = tokio::process::Command::new(bin);
    cmd.hide_window();
    cmd.arg("--location")
        .arg("--fail")
        .arg("--silent")
        .arg("--show-error")
        .arg("--continue-at")
        .arg("-")
        .arg("--output")
        .arg(&part);
    if curl_supports_http3(bin) {
        cmd.arg("--http3");
    }
    if let Some(p) = proxy.filter(|s| !s.trim().is_empty()) {
        cmd.arg("--proxy").arg(p);
    }
    if let Some(hdrs) = headers {
        for (k, v) in hdrs {
            if let Ok(vs) = v.to_str() {
                cmd.arg("-H").arg(format!("{}: {}", k.as_str(), vs));
            }
        }
    }
    cmd.arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());

    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| anyhow!("failed to spawn {}: {e}", bin.display()))?;

    let status = if let Some(token) = cancel {
        tokio::select! {
            _ = token.cancelled() => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                return Err(anyhow!("Download cancelled"));
            }
            res = child.wait() => res?,
        }
    } else {
        child.wait().await?
    };

    if !status.success() {
        return Err(anyhow!("curl-impersonate exited with status {status}"));
    }
    tokio::fs::rename(&part, output).await?;
    let bytes = tokio::fs::metadata(output).await?.len();
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_table_skips_headers_and_unavailable_clients() {
        let table = "[info] Available impersonate targets
Client          OS           Source
--------------------------------------
Chrome-133      Macos-15     curl_cffi
Safari-17.2     Ios-17.2     curl_cffi
Chrome-131      Android-14   curl_cffi
Firefox         -            curl_cffi
Edge            -            curl_cffi (unavailable)";
        let flags: Vec<_> = parse_targets(table)
            .iter()
            .map(ImpersonateTarget::as_flag_value)
            .collect();
        assert_eq!(
            flags,
            [
                "Chrome-133:Macos-15",
                "Safari-17.2:Ios-17.2",
                "Chrome-131:Android-14",
                "Firefox"
            ]
        );
        assert!(parse_targets("").is_empty());
    }

    #[test]
    fn browser_defaults_do_not_overwrite_caller_headers() {
        let mut custom = HeaderMap::new();
        custom.insert(
            reqwest::header::USER_AGENT,
            HeaderValue::from_static("CustomUA/1.0"),
        );
        let merged = apply_browser_defaults(Some(custom), "https://cdn.example.org/files/a.zip");
        assert_eq!(merged.get("user-agent").unwrap(), "CustomUA/1.0");
        assert!(merged.contains_key("sec-ch-ua"));
        assert_eq!(
            merged.get(reqwest::header::REFERER).unwrap(),
            "https://cdn.example.org/"
        );
    }
}
