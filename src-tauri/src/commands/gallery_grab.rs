use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Mutex;

use serde::Serialize;
use tauri::Emitter;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::sync::CancellationToken;

const IMAGE_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "avif", "bmp", "tif", "tiff", "heic", "jxl",
];
const VIDEO_EXTS: &[&str] = &["mp4", "webm", "mkv", "mov", "m4v", "avi"];

static CURRENT: Mutex<Option<CancellationToken>> = Mutex::new(None);

#[derive(Debug, Clone, Serialize)]
pub struct GalleryGrabResult {
    pub folder: String,
    pub files: usize,
    pub bytes: u64,
    pub skipped: usize,
}

#[derive(Debug, Clone, Serialize)]
struct GalleryGrabProgress {
    files: usize,
    skipped: usize,
    last: String,
}

fn quoted(exts: &[&str]) -> String {
    exts.iter()
        .map(|e| format!("'{e}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn kind_filter(kinds: &[String]) -> Option<String> {
    let has = |k: &str| kinds.iter().any(|x| x == k);
    let (img, vid, other) = (has("images"), has("videos"), has("other"));
    if (img && vid && other) || (!img && !vid && !other) {
        return None;
    }
    if other {
        let mut dropped: Vec<&str> = Vec::new();
        if !img {
            dropped.extend(IMAGE_EXTS);
        }
        if !vid {
            dropped.extend(VIDEO_EXTS);
        }
        return Some(format!("extension.lower() not in ({})", quoted(&dropped)));
    }
    let mut kept: Vec<&str> = Vec::new();
    if img {
        kept.extend(IMAGE_EXTS);
    }
    if vid {
        kept.extend(VIDEO_EXTS);
    }
    Some(format!("extension.lower() in ({})", quoted(&kept)))
}

pub fn grab_args(
    url: &str,
    output_dir: &str,
    kinds: &[String],
    min_kb: Option<u32>,
    cookies: Option<&std::path::Path>,
) -> Vec<String> {
    let mut a = vec![
        "--no-colors".to_string(),
        "-d".to_string(),
        output_dir.to_string(),
    ];
    if let Some(expr) = kind_filter(kinds) {
        a.push("--filter".to_string());
        a.push(expr);
    }
    if let Some(kb) = min_kb.filter(|kb| *kb > 0) {
        a.push("--filesize-min".to_string());
        a.push(format!("{kb}k"));
    }
    append_gallery_source(&mut a, url, cookies);
    a
}

pub(super) fn append_gallery_source(
    args: &mut Vec<String>,
    url: &str,
    cookies: Option<&std::path::Path>,
) {
    if let Some(path) = cookies {
        args.push("--cookies".to_string());
        args.push(path.to_string_lossy().into_owned());
    }
    // gallery-dl treats everything after this separator as input URLs.
    args.push("--".to_string());
    args.push(url.to_string());
}

fn gallery_error(line: &str, cookies: Option<&std::path::Path>) -> Option<String> {
    let detail = line.rsplit_once("[error]")?.1.trim();
    if let Some(name) = cookies.and_then(|path| path.file_name()) {
        if detail.contains(name.to_string_lossy().as_ref()) {
            return Some("gallery-dl could not read the session file".to_string());
        }
    }
    Some(detail.chars().take(1024).collect())
}

pub(super) async fn last_gallery_error(
    stderr: tokio::process::ChildStderr,
    cookies: Option<PathBuf>,
) -> Option<String> {
    let mut last = None;
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if let Some(detail) = gallery_error(&line, cookies.as_deref()) {
            last = Some(detail);
        }
    }
    last
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gallery_grab(
    app: tauri::AppHandle,
    url: String,
    output_dir: String,
    kinds: Vec<String>,
    min_kb: Option<u32>,
) -> Result<GalleryGrabResult, String> {
    let url = url.trim().to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Paste a web address that starts with http:// or https://".to_string());
    }
    omniget_core::core::platform_optout::ensure_allowed(&url)?;
    if output_dir.trim().is_empty() {
        return Err("Choose a download folder first".to_string());
    }
    std::fs::create_dir_all(&output_dir).map_err(|e| e.to_string())?;
    let bin = omniget_core::core::dependencies::ensure_gallerydl()
        .await
        .ok_or_else(|| "gallery-dl is not available on this computer".to_string())?;

    let cookies = url::Url::parse(&url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .and_then(|host| omniget_core::platforms::cookie_provider::cookie_path_for(&host))
        .filter(|f| std::fs::metadata(f).map(|m| m.len() > 0).unwrap_or(false));

    let token = CancellationToken::new();
    {
        let mut cur = CURRENT.lock().map_err(|e| e.to_string())?;
        if cur.is_some() {
            return Err("A gallery is already downloading".to_string());
        }
        *cur = Some(token.clone());
    }
    let result = run(
        &app,
        &bin,
        &url,
        &output_dir,
        &kinds,
        min_kb,
        cookies,
        token,
    )
    .await;
    if let Ok(mut cur) = CURRENT.lock() {
        *cur = None;
    }
    result
}

#[allow(clippy::too_many_arguments)]
async fn run(
    app: &tauri::AppHandle,
    bin: &std::path::Path,
    url: &str,
    output_dir: &str,
    kinds: &[String],
    min_kb: Option<u32>,
    cookies: Option<PathBuf>,
    token: CancellationToken,
) -> Result<GalleryGrabResult, String> {
    let mut cmd = omniget_core::core::process::command(bin);
    cmd.args(grab_args(
        url,
        output_dir,
        kinds,
        min_kb,
        cookies.as_deref(),
    ))
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start gallery-dl: {e}"))?;
    let stdout = child.stdout.take().ok_or("No output from gallery-dl")?;
    let stderr = child.stderr.take().ok_or("No output from gallery-dl")?;

    let app2 = app.clone();
    let reader = tokio::spawn(async move {
        let mut saved: Vec<PathBuf> = Vec::new();
        let mut skipped = 0usize;
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let line = line.trim();
            if line.is_empty() || line.starts_with('[') {
                continue;
            }
            if line.starts_with('#') {
                skipped += 1;
            } else {
                saved.push(PathBuf::from(line));
            }
            let last = std::path::Path::new(line.trim_start_matches("# "))
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let _ = app2.emit(
                "gallery-grab-progress",
                GalleryGrabProgress {
                    files: saved.len(),
                    skipped,
                    last,
                },
            );
        }
        (saved, skipped)
    });
    let err_reader = tokio::spawn(last_gallery_error(stderr, cookies));

    let status = tokio::select! {
        s = child.wait() => s.map_err(|e| e.to_string())?,
        _ = token.cancelled() => {
            let _ = child.kill().await;
            return Err("Cancelled".to_string());
        }
    };
    let (saved, skipped) = reader.await.unwrap_or_default();
    let error = err_reader.await.unwrap_or_default();
    let bytes: u64 = saved
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .sum();
    let folder = saved
        .first()
        .and_then(|p| p.parent())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| output_dir.to_string());

    if !status.success() && saved.is_empty() {
        return Err(error.unwrap_or_else(|| "gallery-dl could not read this page".to_string()));
    }
    Ok(GalleryGrabResult {
        folder,
        files: saved.len(),
        bytes,
        skipped,
    })
}

#[tauri::command(root = "omniget_ipc")]
pub fn gallery_grab_cancel() -> bool {
    match CURRENT.lock() {
        Ok(cur) => cur.as_ref().map(|t| t.cancel()).is_some(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn grab_places_cookie_options_before_the_only_url() {
        let url = "https://example.test/gallery";
        let cookies = Path::new("session files/example.txt");
        for session in [None, Some(cookies)] {
            let args = grab_args(url, "media", &[], Some(50), session);
            let mut expected = vec!["--no-colors", "-d", "media", "--filesize-min", "50k"];
            if session.is_some() {
                expected.extend(["--cookies", "session files/example.txt"]);
            }
            expected.extend(["--", url]);
            assert_eq!(args, expected);
        }
    }

    #[test]
    fn gallery_errors_do_not_reveal_the_session_file() {
        let cookies = Some(Path::new("session files/example.txt"));
        assert_eq!(gallery_error("info", cookies), None);
        assert_eq!(
            gallery_error("[error] HTTP 404", cookies).as_deref(),
            Some("HTTP 404")
        );
        assert_eq!(
            gallery_error(
                "[error] Could not open 'session files/example.txt'",
                cookies
            )
            .as_deref(),
            Some("gallery-dl could not read the session file")
        );
    }
}
