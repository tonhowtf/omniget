pub mod input;
pub mod keys;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
pub mod refs;
pub mod screen;
pub mod types;
#[cfg(target_os = "windows")]
mod windows;

use std::collections::VecDeque;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

pub use refs::SnapshotRegistry;
pub use types::{
    ActBatchRequest, ActBatchResult, ActBatchStepResult, ActRequest, ActResult, ActionMode,
    AppInfo, DesktopAction, DesktopError, ElementNode, ImageFormat, PermissionsStatus, Rect,
    ScreenshotRequest, ScreenshotResult, SnapshotRequest, SnapshotResponse, WindowInfo,
};

#[cfg(target_os = "windows")]
static STEP_IN: OnceLock<fn()> = OnceLock::new();

#[cfg(target_os = "windows")]
pub fn step_in_with(step: fn()) {
    let _ = STEP_IN.set(step);
}

// WHY: a program that serves the lock screen has to join the desktop in front before every look or key.
#[cfg(target_os = "windows")]
fn step_in() {
    if let Some(step) = STEP_IN.get() {
        step();
    }
}

const MAX_CAPTURE_FILES: usize = 32;
const MAX_BATCH_STEPS: usize = 20;
const PERMISSIONS_CACHE_TTL: Duration = Duration::from_secs(3);

pub fn write_bounded_temp_capture(
    ext: &str,
    bytes: &[u8],
) -> Result<(String, PathBuf), DesktopError> {
    let clean_ext = match ext.trim().to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "jpg",
        "webp" => "webp",
        "png" => "png",
        _ => "jpg",
    };
    let capture_id = format!("cap_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
    let out_path = std::env::temp_dir().join(format!("omniget-{capture_id}.{clean_ext}"));
    std::fs::write(&out_path, bytes)
        .map_err(|e| DesktopError::CaptureFailed(format!("write capture: {e}")))?;

    static CAPTURES: OnceLock<Mutex<VecDeque<PathBuf>>> = OnceLock::new();
    let lock = CAPTURES.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_CAPTURE_FILES)));
    let evicted = {
        let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
        q.push_back(out_path.clone());
        let mut old = Vec::new();
        while q.len() > MAX_CAPTURE_FILES {
            if let Some(p) = q.pop_front() {
                old.push(p);
            }
        }
        old
    };
    for p in evicted {
        let _ = std::fs::remove_file(p);
    }

    Ok((capture_id, out_path))
}

pub(crate) fn encode_image(
    img: &image::DynamicImage,
    format: ImageFormat,
    quality: u8,
) -> Result<(&'static str, Vec<u8>), DesktopError> {
    let mut out = Cursor::new(Vec::new());
    match format {
        ImageFormat::Webp => {
            img.write_to(&mut out, image::ImageFormat::WebP)
                .map_err(|e| DesktopError::CaptureFailed(format!("encode webp: {e}")))?;
            Ok(("webp", out.into_inner()))
        }
        ImageFormat::Jpeg => {
            let rgb = img.to_rgb8();
            let mut enc =
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(30, 95));
            enc.encode_image(&rgb)
                .map_err(|e| DesktopError::CaptureFailed(format!("encode jpeg: {e}")))?;
            Ok(("jpg", out.into_inner()))
        }
        ImageFormat::Png => {
            img.write_to(&mut out, image::ImageFormat::Png)
                .map_err(|e| DesktopError::CaptureFailed(format!("encode png: {e}")))?;
            Ok(("png", out.into_inner()))
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "linux", test))]
fn pick_window(
    windows: Vec<WindowInfo>,
    app: Option<&str>,
    pid: Option<u32>,
    window_id: Option<u64>,
) -> Result<WindowInfo, DesktopError> {
    let mut windows = windows.into_iter();
    if let Some(id) = window_id {
        return windows
            .find(|w| w.id == id)
            .ok_or_else(|| DesktopError::WindowNotFound(format!("window {id} not found")));
    }
    if let Some(pid) = pid {
        return windows
            .find(|w| w.pid == pid)
            .ok_or_else(|| DesktopError::AppNotFound(format!("no window for pid {pid}")));
    }
    if let Some(name) = app.map(str::trim).filter(|s| !s.is_empty()) {
        let needle = name.to_lowercase();
        return windows
            .find(|w| {
                w.app.to_lowercase().contains(&needle) || w.title.to_lowercase().contains(&needle)
            })
            .ok_or_else(|| {
                DesktopError::AppNotFound(format!("no running window matches {name:?}"))
            });
    }
    let all: Vec<_> = windows.collect();
    all.iter()
        .find(|w| w.focused)
        .or_else(|| all.first())
        .cloned()
        .ok_or_else(|| DesktopError::WindowNotFound("no visible window found".into()))
}

pub(crate) fn main_screen() -> Option<Rect> {
    screen::displays().ok()?.first().map(|d| d.bounds)
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn finish_screenshot(
    req: &ScreenshotRequest,
    reg: &SnapshotRegistry,
    img: image::DynamicImage,
    win: Option<&WindowInfo>,
    start: Instant,
) -> Result<ScreenshotResult, DesktopError> {
    use base64::Engine as _;

    let (original_width, original_height) = (img.width(), img.height());
    let max_side = req.max_side.clamp(128, 4096);
    let resized = if original_width > max_side || original_height > max_side {
        img.resize(max_side, max_side, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let (ext, encoded) = encode_image(&resized, req.format, req.quality)?;
    let hash = format!("{:016x}", xxhash_rust::xxh3::xxh3_64(&encoded));
    let key = win.map_or_else(|| "screen:main".into(), |w| format!("win:{}", w.id));
    let changed = reg.record_frame_hash(&key, &hash);
    let (capture_id, path) = write_bounded_temp_capture(ext, &encoded)?;
    let base64 = (req.inline_base64 && encoded.len() <= 2 * 1024 * 1024)
        .then(|| base64::engine::general_purpose::STANDARD.encode(&encoded));
    Ok(ScreenshotResult {
        capture_id,
        hash,
        changed,
        width: resized.width(),
        height: resized.height(),
        original_width,
        original_height,
        format: ext.into(),
        bytes: encoded.len(),
        path: Some(path.display().to_string()),
        base64,
        window_id: win.map(|w| w.id),
        app: win.map(|w| w.app.clone()),
        bounds: win.map(|w| w.bounds).or_else(main_screen),
        elapsed_ms: start.elapsed().as_millis() as u64,
        untrusted: true,
    })
}

pub fn permissions_sync() -> PermissionsStatus {
    #[cfg(target_os = "macos")]
    {
        macos::permissions()
    }
    #[cfg(target_os = "windows")]
    {
        windows::permissions()
    }
    #[cfg(target_os = "linux")]
    {
        linux::permissions()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        PermissionsStatus {
            os: std::env::consts::OS.into(),
            accessibility: false,
            screen_recording: false,
            guide: vec!["unsupported OS".into()],
        }
    }
}

pub async fn permissions() -> PermissionsStatus {
    let fresh = tokio::task::spawn_blocking(permissions_sync)
        .await
        .unwrap_or_else(|_| permissions_sync());
    if let Some(lock) = PERMS_CACHE.get() {
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        *g = (Instant::now(), fresh.clone());
    }
    fresh
}

static PERMS_CACHE: OnceLock<Mutex<(Instant, PermissionsStatus)>> = OnceLock::new();

pub async fn permissions_cached() -> PermissionsStatus {
    if let Some(lock) = PERMS_CACHE.get() {
        let g = lock.lock().unwrap_or_else(|e| e.into_inner());
        if g.0.elapsed() < PERMISSIONS_CACHE_TTL {
            return g.1.clone();
        }
    }
    let fresh = tokio::task::spawn_blocking(permissions_sync)
        .await
        .unwrap_or_else(|_| permissions_sync());
    let lock = PERMS_CACHE.get_or_init(|| Mutex::new((Instant::now(), fresh.clone())));
    let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
    *g = (Instant::now(), fresh.clone());
    fresh
}

pub async fn list_apps() -> Result<Vec<AppInfo>, DesktopError> {
    tokio::task::spawn_blocking(|| {
        #[cfg(target_os = "macos")]
        {
            macos::list_apps()
        }
        #[cfg(target_os = "windows")]
        {
            windows::list_apps()
        }
        #[cfg(target_os = "linux")]
        {
            linux::list_apps()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Err(DesktopError::UnsupportedPlatform("unsupported OS".into()))
        }
    })
    .await
    .map_err(|e| DesktopError::ActionFailed(e.to_string()))?
}

pub async fn list_windows() -> Result<Vec<WindowInfo>, DesktopError> {
    tokio::task::spawn_blocking(|| {
        #[cfg(target_os = "macos")]
        {
            macos::list_windows()
        }
        #[cfg(target_os = "windows")]
        {
            windows::list_windows()
        }
        #[cfg(target_os = "linux")]
        {
            linux::list_windows()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Err(DesktopError::UnsupportedPlatform("unsupported OS".into()))
        }
    })
    .await
    .map_err(|e| DesktopError::ActionFailed(e.to_string()))?
}

pub async fn snapshot(req: SnapshotRequest) -> Result<SnapshotResponse, DesktopError> {
    tokio::task::spawn_blocking(move || {
        let reg = SnapshotRegistry::global();
        #[cfg(target_os = "macos")]
        {
            macos::snapshot(&req, reg)
        }
        #[cfg(target_os = "windows")]
        {
            windows::snapshot(&req, reg)
        }
        #[cfg(target_os = "linux")]
        {
            linux::snapshot(&req, reg)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = (req, reg);
            Err(DesktopError::UnsupportedPlatform("unsupported OS".into()))
        }
    })
    .await
    .map_err(|e| DesktopError::ActionFailed(e.to_string()))?
}

pub async fn act(req: ActRequest) -> Result<ActResult, DesktopError> {
    let settle = req.settle_ms.min(2000);
    let start = Instant::now();
    input::pressed();
    let done = tokio::task::spawn_blocking(move || {
        let reg = SnapshotRegistry::global();
        #[cfg(target_os = "macos")]
        {
            macos::act(&req, reg)
        }
        #[cfg(target_os = "windows")]
        {
            windows::act(&req, reg)
        }
        #[cfg(target_os = "linux")]
        {
            linux::act(&req, reg)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = (req, reg);
            Err(DesktopError::UnsupportedPlatform("unsupported OS".into()))
        }
    })
    .await;
    input::pressed();
    let mut res = done.map_err(|e| DesktopError::ActionFailed(e.to_string()))??;
    if settle > 0 {
        tokio::time::sleep(Duration::from_millis(settle)).await;
    }
    res.elapsed_ms = start.elapsed().as_millis() as u64;
    Ok(res)
}

pub async fn act_batch(req: ActBatchRequest) -> Result<ActBatchResult, DesktopError> {
    if req.steps.is_empty() {
        return Err(DesktopError::InvalidInput(
            "steps must contain at least 1 action".into(),
        ));
    }
    if req.steps.len() > MAX_BATCH_STEPS {
        return Err(DesktopError::InvalidInput(format!(
            "steps exceeds maximum of {MAX_BATCH_STEPS} actions per batch"
        )));
    }
    let start = Instant::now();
    let total = req.steps.len();
    let mut results = Vec::with_capacity(total);
    let mut all_ok = true;
    for (index, step) in req.steps.into_iter().enumerate() {
        match act(step).await {
            Ok(res) => results.push(ActBatchStepResult {
                index,
                ok: true,
                result: Some(res),
                error: None,
            }),
            Err(err) => {
                all_ok = false;
                results.push(ActBatchStepResult {
                    index,
                    ok: false,
                    result: None,
                    error: Some(err.to_error_json()["error"].clone()),
                });
                if req.stop_on_error {
                    break;
                }
            }
        }
    }
    let snapshot_out = if let Some(snap_req) = req.snapshot_after {
        if all_ok || !req.stop_on_error {
            snapshot(snap_req).await.ok()
        } else {
            None
        }
    } else {
        None
    };
    Ok(ActBatchResult {
        ok: all_ok,
        executed: results.len(),
        total,
        results,
        snapshot: snapshot_out,
        elapsed_ms: start.elapsed().as_millis() as u64,
    })
}

pub async fn screenshot(req: ScreenshotRequest) -> Result<ScreenshotResult, DesktopError> {
    tokio::task::spawn_blocking(move || {
        let reg = SnapshotRegistry::global();
        #[cfg(target_os = "macos")]
        {
            macos::screenshot(&req, reg)
        }
        #[cfg(target_os = "windows")]
        {
            windows::screenshot(&req, reg)
        }
        #[cfg(target_os = "linux")]
        {
            linux::screenshot(&req, reg)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = (req, reg);
            Err(DesktopError::UnsupportedPlatform("unsupported OS".into()))
        }
    })
    .await
    .map_err(|e| DesktopError::CaptureFailed(e.to_string()))?
}

pub fn is_write_op(op: &str) -> bool {
    matches!(op, "act" | "act_batch")
}

fn validate_request(value: &Value, depth: u8, remaining: &mut usize) -> Result<(), DesktopError> {
    let invalid = || DesktopError::InvalidInput("desktop request exceeds limits".into());
    if depth > 5 {
        return Err(invalid());
    }
    let size = value.as_str().map_or(1, |s| s.len() + 1);
    *remaining = remaining.checked_sub(size).ok_or_else(invalid)?;
    match value {
        Value::Object(fields) if fields.len() <= 32 => {
            for (name, v) in fields {
                if name.len() > 64 {
                    return Err(invalid());
                }
                validate_request(v, depth + 1, remaining)?;
            }
        }
        Value::Array(items) if items.len() <= MAX_BATCH_STEPS => {
            for v in items {
                validate_request(v, depth + 1, remaining)?;
            }
        }
        Value::Object(_) | Value::Array(_) => return Err(invalid()),
        _ => {}
    }
    Ok(())
}

pub async fn dispatch_json(args: &Value) -> Result<Value, DesktopError> {
    let mut remaining = 1024 * 1024;
    validate_request(args, 0, &mut remaining)?;
    let op = args["op"]
        .as_str()
        .ok_or_else(|| DesktopError::InvalidInput("op is required".into()))?;
    match op {
        "permissions" => serde_json::to_value(permissions().await)
            .map_err(|e| DesktopError::ActionFailed(e.to_string())),
        "apps" => {
            let apps = list_apps().await?;
            Ok(json!({ "apps": apps, "total": apps.len(), "untrusted": true }))
        }
        "windows" => {
            let mut wins = list_windows().await?;
            if let Some(filter) = args["app"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let needle = filter.to_ascii_lowercase();
                wins.retain(|w| w.app.to_ascii_lowercase().contains(&needle));
            }
            let total = wins.len();
            let limit = args["limit"].as_u64().unwrap_or(100).clamp(1, 200) as usize;
            let truncated = total > limit;
            wins.truncate(limit);
            Ok(json!({
                "windows": wins,
                "total": total,
                "truncated": truncated,
                "untrusted": true,
            }))
        }
        "snapshot" => {
            let req: SnapshotRequest = serde::Deserialize::deserialize(args)
                .map_err(|e: serde_json::Error| DesktopError::InvalidInput(e.to_string()))?;
            let resp = snapshot(req).await?;
            serde_json::to_value(resp).map_err(|e| DesktopError::ActionFailed(e.to_string()))
        }
        "act" => {
            let req: ActRequest = serde::Deserialize::deserialize(args)
                .map_err(|e: serde_json::Error| DesktopError::InvalidInput(e.to_string()))?;
            let resp = act(req).await?;
            serde_json::to_value(resp).map_err(|e| DesktopError::ActionFailed(e.to_string()))
        }
        "act_batch" => {
            let req: ActBatchRequest = serde::Deserialize::deserialize(args)
                .map_err(|e: serde_json::Error| DesktopError::InvalidInput(e.to_string()))?;
            let resp = act_batch(req).await?;
            serde_json::to_value(resp).map_err(|e| DesktopError::ActionFailed(e.to_string()))
        }
        "screenshot" => {
            let req: ScreenshotRequest = serde::Deserialize::deserialize(args)
                .map_err(|e: serde_json::Error| DesktopError::InvalidInput(e.to_string()))?;
            let resp = screenshot(req).await?;
            serde_json::to_value(resp).map_err(|e| DesktopError::CaptureFailed(e.to_string()))
        }
        other => Err(DesktopError::InvalidInput(format!(
            "unknown desktop op {other:?}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_desktop_batches_before_reading_actions() {
        let step = json!({"action":"key", "modifiers":["shift"], "key":"x"});
        let mut budget = 8192;
        assert!(validate_request(
            &json!({"steps":vec![step.clone(); MAX_BATCH_STEPS]}),
            0,
            &mut budget
        )
        .is_ok());
        assert!(validate_request(
            &json!({"steps":vec![step; MAX_BATCH_STEPS + 1]}),
            0,
            &mut budget
        )
        .is_err());
    }

    #[test]
    fn the_window_asked_for_is_the_one_used_and_never_another() {
        let window = |id: u64, pid: u32, app: &str, title: &str, focused: bool| WindowInfo {
            id,
            pid,
            app: app.into(),
            title: title.into(),
            bounds: Rect {
                x: 0.0,
                y: 0.0,
                w: 800.0,
                h: 600.0,
            },
            on_screen: true,
            focused,
        };
        let open = || {
            vec![
                window(1, 10, "Notepad", "Notes", false),
                window(2, 20, "Browser", "Bank", true),
                window(3, 20, "Browser", "Mail", false),
            ]
        };
        let picked = |app, pid, id| {
            pick_window(open(), app, pid, id)
                .map(|w| w.id)
                .map_err(|_| ())
        };

        assert_eq!(picked(None, None, Some(3)), Ok(3));
        assert_eq!(picked(None, None, Some(9)), Err(()));
        assert_eq!(picked(None, Some(10), None), Ok(1));
        assert_eq!(picked(None, Some(99), None), Err(()));
        assert_eq!(picked(Some("notepad"), None, None), Ok(1));
        assert_eq!(picked(Some("mail"), None, None), Ok(3));
        assert_eq!(picked(Some("Photos"), None, None), Err(()));
        assert_eq!(picked(Some("  "), None, None), Ok(2));
        assert_eq!(picked(None, None, None), Ok(2));
        assert!(pick_window(Vec::new(), None, None, None).is_err());
    }

    #[test]
    fn encodes_webp_jpeg_and_png() {
        let img = image::DynamicImage::new_rgba8(16, 16);
        let (ext_w, bytes_w) = encode_image(&img, ImageFormat::Webp, 80).unwrap();
        assert_eq!(ext_w, "webp");
        assert!(!bytes_w.is_empty());
        let (ext_j, bytes_j) = encode_image(&img, ImageFormat::Jpeg, 80).unwrap();
        assert_eq!(ext_j, "jpg");
        assert!(!bytes_j.is_empty());
        let (ext_p, bytes_p) = encode_image(&img, ImageFormat::Png, 80).unwrap();
        assert_eq!(ext_p, "png");
        assert!(!bytes_p.is_empty());
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_lists_windows_and_checks_permissions() {
        let perm = permissions().await;
        assert_eq!(perm.os, "macos");
        let wins = list_windows().await.unwrap();
        assert!(wins.len() < 10_000);
    }

    #[test]
    fn compact_element_json_roundtrips_and_rounds_coords() {
        let node = ElementNode {
            ref_id: "@s12345678:e0".into(),
            role: "AXButton".into(),
            title: Some("Save".into()),
            value: None,
            description: None,
            enabled: true,
            focused: false,
            actions: vec!["AXPress".into()],
            bounds: Some(Rect {
                x: 10.0,
                y: 20.44,
                w: 80.56,
                h: 32.0,
            }),
            depth: 2,
        };
        let s = serde_json::to_string(&node).unwrap();
        assert!(!s.contains("\"enabled\""));
        assert!(!s.contains("\"focused\""));
        assert!(s.contains("\"x\":10,"));
        assert!(s.contains("\"y\":20.4,"));
        let back: ElementNode = serde_json::from_str(&s).unwrap();
        assert!(back.enabled);
        assert!(!back.focused);
        assert_eq!(back.bounds.unwrap().x, 10.0);

        let disabled_focused = ElementNode {
            enabled: false,
            focused: true,
            ..node
        };
        let s2 = serde_json::to_string(&disabled_focused).unwrap();
        assert!(s2.contains("\"enabled\":false"));
        assert!(s2.contains("\"focused\":true"));
    }

    #[test]
    fn bounded_temp_capture_evicts_oldest_files() {
        let mut paths = Vec::new();
        for _ in 0..(MAX_CAPTURE_FILES + 4) {
            let (_, p) = write_bounded_temp_capture("jpg", b"fake-jpeg").unwrap();
            paths.push(p);
        }
        assert!(!paths[0].exists());
        assert!(paths.last().unwrap().exists());
        for p in paths {
            let _ = std::fs::remove_file(p);
        }
    }

    #[tokio::test]
    async fn act_batch_validates_bounds() {
        let empty = act_batch(ActBatchRequest {
            steps: vec![],
            stop_on_error: true,
            snapshot_after: None,
        })
        .await;
        assert!(matches!(empty, Err(DesktopError::InvalidInput(_))));
    }

    #[test]
    #[ignore]
    fn benchmark_desktop_core_suite() {
        use std::time::Instant;

        fn stats(samples_us: &mut [u128]) -> (f64, f64, f64, f64) {
            samples_us.sort_unstable();
            let n = samples_us.len();
            let p = |q: f64| -> f64 {
                let idx = ((n as f64 - 1.0) * q).round() as usize;
                samples_us[idx.min(n - 1)] as f64 / 1000.0
            };
            (p(0.0), p(0.50), p(0.95), p(0.99))
        }

        println!("\n=== DESKTOP CORE BENCHMARK ===");

        let mut perm_us = Vec::with_capacity(50);
        for _ in 0..50 {
            let t = Instant::now();
            let _ = permissions_sync();
            perm_us.push(t.elapsed().as_micros());
        }
        let (min, p50, p95, p99) = stats(&mut perm_us);
        println!(
            "permissions_sync (50x): min={min:.3}ms p50={p50:.3}ms p95={p95:.3}ms p99={p99:.3}ms"
        );

        #[cfg(target_os = "macos")]
        {
            let mut win_us = Vec::with_capacity(50);
            let mut last_count = 0usize;
            for _ in 0..50 {
                let t = Instant::now();
                let w = macos::list_windows().unwrap();
                last_count = w.len();
                win_us.push(t.elapsed().as_micros());
            }
            let (min, p50, p95, p99) = stats(&mut win_us);
            println!("macos::list_windows ({last_count} wins, 50x): min={min:.3}ms p50={p50:.3}ms p95={p95:.3}ms p99={p99:.3}ms");

            let mut app_us = Vec::with_capacity(50);
            let mut app_count = 0usize;
            for _ in 0..50 {
                let t = Instant::now();
                let a = macos::list_apps().unwrap();
                app_count = a.len();
                app_us.push(t.elapsed().as_micros());
            }
            let (min, p50, p95, p99) = stats(&mut app_us);
            println!("macos::list_apps ({app_count} apps, 50x): min={min:.3}ms p50={p50:.3}ms p95={p95:.3}ms p99={p99:.3}ms");

            let perm = permissions_sync();
            println!(
                "macos permissions: accessibility={} screen_recording={}",
                perm.accessibility, perm.screen_recording
            );
            if perm.accessibility {
                let reg = SnapshotRegistry::new();
                let req = SnapshotRequest {
                    app: Some("Finder".into()),
                    pid: None,
                    window_id: None,
                    max_depth: 6,
                    max_nodes: 250,
                    interactive_only: true,
                    query: None,
                };
                let mut snap_us = Vec::with_capacity(10);
                let mut node_count = 0usize;
                let mut total_scanned = 0usize;
                let mut json_bytes = 0usize;
                for _ in 0..10 {
                    let t = Instant::now();
                    if let Ok(resp) = macos::snapshot(&req, &reg) {
                        snap_us.push(t.elapsed().as_micros());
                        node_count = resp.elements.len();
                        total_scanned = resp.total_scanned;
                        json_bytes = serde_json::to_vec(&resp).map(|v| v.len()).unwrap_or(0);
                    }
                }
                if !snap_us.is_empty() {
                    let (min, p50, p95, p99) = stats(&mut snap_us);
                    println!(
                        "macos::snapshot Finder ({node_count} elems / {total_scanned} scanned, {json_bytes} B JSON, {}x): min={min:.2}ms p50={p50:.2}ms p95={p95:.2}ms p99={p99:.2}ms",
                        snap_us.len()
                    );
                }
            }
        }

        let reg = SnapshotRegistry::new();
        let sample_nodes: Vec<ElementNode> = (0..120)
            .map(|i| ElementNode {
                ref_id: format!("@s00000001:e{i}"),
                role: if i % 3 == 0 {
                    "AXButton".into()
                } else if i % 3 == 1 {
                    "AXTextField".into()
                } else {
                    "AXMenuItem".into()
                },
                title: Some(format!("Control {i}")),
                description: None,
                value: if i % 3 == 1 {
                    Some(format!("value-{i}"))
                } else {
                    None
                },
                enabled: true,
                focused: i == 0,
                bounds: Some(Rect {
                    x: (i as f64) * 10.123456,
                    y: 42.987654,
                    w: 120.55555,
                    h: 32.11111,
                }),
                actions: vec!["AXPress".into()],
                depth: (i % 6) as u8,
            })
            .collect();
        let sample_locs: Vec<refs::ElementLocator> = (0..120)
            .map(|i| refs::ElementLocator {
                pid: 100,
                window_index: 0,
                window_id: Some(1),
                path: vec![0, i % 10, i],
                role: "AXButton".into(),
                title: Some(format!("Control {i}")),
                bounds: Some(Rect {
                    x: 10.0,
                    y: 20.0,
                    w: 80.0,
                    h: 30.0,
                }),
                actions: vec!["AXPress".into()],
            })
            .collect();
        let t_reg = Instant::now();
        for _ in 0..1000 {
            let sid = reg.insert(sample_locs.clone());
            let r0 = refs::format_ref(&sid, 0);
            let _ = reg.resolve(&r0).unwrap();
        }
        let reg_ms = t_reg.elapsed().as_secs_f64() * 1000.0;
        let sample_json = serde_json::to_vec(&sample_nodes).unwrap();
        println!(
            "SnapshotRegistry insert+resolve (1000x 120 locs): total={reg_ms:.2}ms ({:.3}ms/op), 120-node JSON={} bytes",
            reg_ms / 1000.0,
            sample_json.len()
        );

        let mut img_buf = image::RgbaImage::new(1920, 1080);
        for (x, y, px) in img_buf.enumerate_pixels_mut() {
            let r = ((x * 255) / 1920) as u8;
            let g = ((y * 255) / 1080) as u8;
            let b = (((x ^ y) & 0xff) as u8).wrapping_mul(3);
            *px = image::Rgba([r, g, b, 255]);
        }
        let full_img = image::DynamicImage::ImageRgba8(img_buf);
        let t_resize = Instant::now();
        let resized = full_img.resize(1280, 1280, image::imageops::FilterType::Triangle);
        let resize_ms = t_resize.elapsed().as_secs_f64() * 1000.0;
        println!(
            "image resize 1920x1080 -> {}x{}: {resize_ms:.2}ms",
            resized.width(),
            resized.height()
        );

        for (label, fmt) in [
            ("webp", ImageFormat::Webp),
            ("jpeg-q80", ImageFormat::Jpeg),
            ("png", ImageFormat::Png),
        ] {
            let mut enc_us = Vec::with_capacity(5);
            let mut sz = 0usize;
            for _ in 0..5 {
                let t = Instant::now();
                let (_, bytes) = encode_image(&resized, fmt, 80).unwrap();
                sz = bytes.len();
                enc_us.push(t.elapsed().as_micros());
            }
            let (min, p50, p95, _) = stats(&mut enc_us);
            println!("encode_image {label} (1280x720, 5x): size={sz} B ({:.1} KiB) min={min:.2}ms p50={p50:.2}ms p95={p95:.2}ms", sz as f64 / 1024.0);
        }
    }
}
