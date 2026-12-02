use anyhow::Result;
use serde_json::json;

use crate::commands::serve::normalize_server_url;
use crate::{output, reporter};

async fn probe_local_bridge() -> serde_json::Value {
    match super::agent::Bridge::open() {
        Ok(bridge) => {
            let running = bridge.ready().await;
            json!({
                "running": running,
                "url": bridge.base_url(),
            })
        }
        Err(_) => json!({
            "running": false,
            "url": serde_json::Value::Null,
        }),
    }
}

async fn probe_remote(
    server: Option<String>,
    token: Option<String>,
) -> Result<Option<serde_json::Value>> {
    let Some(srv) = server else {
        return Ok(None);
    };
    let base = normalize_server_url(&srv)?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let mut req = client.get(format!("{base}/api/v1/capabilities"));
    if let Some(ref t) = token {
        req = req.bearer_auth(t);
    }
    let status = match req.send().await {
        Ok(resp) if resp.status().is_success() => {
            let body = resp.json::<serde_json::Value>().await.unwrap_or(json!({}));
            json!({ "ok": true, "url": base, "capabilities": body })
        }
        Ok(resp) => json!({
            "ok": false,
            "url": base,
            "status": resp.status().as_u16(),
        }),
        Err(e) => json!({
            "ok": false,
            "url": base,
            "error": e.to_string(),
        }),
    };
    Ok(Some(status))
}

pub async fn execute(server: Option<String>, token: Option<String>) -> Result<()> {
    let data_dir = omniget_core::core::paths::app_data_dir();
    let cookie_file = reporter::default_cookie_path();

    let (
        (ytdlp, ytdlp_ver),
        (ffmpeg, ffmpeg_ver),
        (gallerydl, gallerydl_ver),
        bridge_status,
        remote_res,
    ) = tokio::join!(
        async {
            let p = omniget_core::core::ytdlp::find_ytdlp().await;
            let v = match &p {
                Some(path) => {
                    omniget_core::core::dependencies::check_version_at_path(path, "yt-dlp").await
                }
                None => None,
            };
            (p, v)
        },
        async {
            let f = omniget_core::core::dependencies::find_tool_with_source("ffmpeg").await;
            let v = match &f {
                Some((path, _)) => {
                    omniget_core::core::dependencies::check_version_at_path(path, "ffmpeg").await
                }
                None => None,
            };
            (f, v)
        },
        async {
            let g = omniget_core::core::dependencies::find_tool_with_source("gallery-dl").await;
            let v = match &g {
                Some((path, _)) => {
                    omniget_core::core::dependencies::check_version_at_path(path, "gallery-dl")
                        .await
                }
                None => None,
            };
            (g, v)
        },
        probe_local_bridge(),
        probe_remote(server, token),
    );
    let remote_status = remote_res?;

    let report = json!({
        "version": env!("CARGO_PKG_VERSION"),
        "data_dir": data_dir.as_ref().map(|p| p.display().to_string()),
        "cookies_file": cookie_file.as_ref().map(|p| p.display().to_string()),
        "bridge": bridge_status,
        "tools": {
            "yt_dlp": {
                "found": ytdlp.is_some(),
                "path": ytdlp.as_ref().map(|p| p.display().to_string()),
                "version": ytdlp_ver,
            },
            "ffmpeg": {
                "found": ffmpeg.is_some(),
                "path": ffmpeg.as_ref().map(|(p, _)| p.display().to_string()),
                "source": ffmpeg.as_ref().map(|(_, s)| *s),
                "version": ffmpeg_ver,
            },
            "gallery_dl": {
                "found": gallerydl.is_some(),
                "path": gallerydl.as_ref().map(|(p, _)| p.display().to_string()),
                "source": gallerydl.as_ref().map(|(_, s)| *s),
                "version": gallerydl_ver,
            },
        },
        "remote": remote_status,
    });

    if output::is_json_mode() {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    println!("OmniGet Doctor v{}", env!("CARGO_PKG_VERSION"));
    println!(
        "  Data dir   : {}",
        data_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "(unresolved)".into())
    );
    println!(
        "  Cookies    : {}",
        cookie_file
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "(none — import with `omniget import-cookies <file>`)".into())
    );
    println!(
        "  Bridge     : {}",
        match (
            bridge_status["running"].as_bool().unwrap_or(false),
            bridge_status["url"].as_str(),
        ) {
            (true, Some(url)) => format!("running ({url})"),
            (false, Some(url)) => format!("not running (configured: {url})"),
            _ => "not configured".into(),
        }
    );
    println!(
        "  yt-dlp     : {}",
        match (&ytdlp, &ytdlp_ver) {
            (Some(p), Some(v)) => format!("ok ({v}) — {}", p.display()),
            (Some(p), None) => format!("ok — {}", p.display()),
            (None, _) => "missing (run `omniget deps install yt-dlp`)".into(),
        }
    );
    println!(
        "  ffmpeg     : {}",
        match (&ffmpeg, &ffmpeg_ver) {
            (Some((p, src)), Some(v)) => format!("ok ({v}, {src}) — {}", p.display()),
            (Some((p, src)), None) => format!("ok ({src}) — {}", p.display()),
            (None, _) => "missing (run `omniget deps install ffmpeg`)".into(),
        }
    );
    println!(
        "  gallery-dl : {}",
        match (&gallerydl, &gallerydl_ver) {
            (Some((p, src)), Some(v)) => format!("ok ({v}, {src}) — {}", p.display()),
            (Some((p, src)), None) => format!("ok ({src}) — {}", p.display()),
            (None, _) => "missing (optional — `omniget deps install gallery-dl`)".into(),
        }
    );
    if let Some(r) = report["remote"].as_object() {
        let ok = r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        let url = r.get("url").and_then(|v| v.as_str()).unwrap_or("");
        println!(
            "  Server     : {} ({})",
            if ok { "reachable" } else { "unreachable" },
            url
        );
    }

    Ok(())
}
