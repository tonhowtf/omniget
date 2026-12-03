use std::collections::HashMap;
use std::time::Instant;

use base64::Engine as _;
use image::GenericImageView;
use xxhash_rust::xxh3::xxh3_64;

use super::refs::SnapshotRegistry;
use super::types::{
    ActRequest, ActResult, AppInfo, DesktopAction, DesktopError, PermissionsStatus, Rect,
    ScreenshotRequest, ScreenshotResult, SnapshotRequest, SnapshotResponse, WindowInfo,
};

fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

pub fn permissions() -> PermissionsStatus {
    let wayland = is_wayland();
    let has_xdotool = which_exists("xdotool");
    let has_capture = which_exists("grim") || which_exists("scrot") || which_exists("import");
    let mut guide = Vec::new();
    if wayland {
        guide.push("Wayland restricts background GUI input; X11 + xdotool/wmctrl provides fuller desktop control".into());
    } else if !has_xdotool {
        guide.push("Install xdotool and wmctrl for X11 desktop automation".into());
    }
    if !has_capture {
        guide.push(
            "Install grim (Wayland) or scrot/ImageMagick import (X11) for screenshots".into(),
        );
    }
    PermissionsStatus {
        os: "linux".into(),
        accessibility: !wayland && has_xdotool,
        screen_recording: has_capture,
        guide,
    }
}

fn which_exists(bin: &str) -> bool {
    crate::core::process::std_command("sh")
        .args(["-c", &format!("command -v {bin} >/dev/null 2>&1")])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn list_windows() -> Result<Vec<WindowInfo>, DesktopError> {
    let out = crate::core::process::std_command("wmctrl")
        .args(["-l", "-p", "-G"])
        .output()
        .map_err(|_| DesktopError::UnsupportedPlatform("wmctrl not found on Linux host".into()))?;
    if !out.status.success() {
        return Err(DesktopError::CaptureFailed("wmctrl failed".into()));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut windows = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 9 {
            continue;
        }
        let id = u64::from_str_radix(parts[0].trim_start_matches("0x"), 16).unwrap_or(0);
        let pid = parts[2].parse::<u32>().unwrap_or(0);
        let x = parts[3].parse::<f64>().unwrap_or(0.0);
        let y = parts[4].parse::<f64>().unwrap_or(0.0);
        let w = parts[5].parse::<f64>().unwrap_or(0.0);
        let h = parts[6].parse::<f64>().unwrap_or(0.0);
        let title = parts[8..].join(" ");
        windows.push(WindowInfo {
            id,
            pid,
            app: parts[7].to_string(),
            title,
            bounds: Rect { x, y, w, h },
            on_screen: true,
            focused: false,
        });
    }
    Ok(windows)
}

pub fn list_apps() -> Result<Vec<AppInfo>, DesktopError> {
    let windows = list_windows()?;
    let mut by_pid: HashMap<u32, AppInfo> = HashMap::new();
    for w in windows {
        let entry = by_pid.entry(w.pid).or_insert_with(|| AppInfo {
            pid: w.pid,
            name: w.app.clone(),
            bundle_id: None,
            frontmost: w.focused,
            windows: 0,
        });
        entry.windows += 1;
    }
    Ok(by_pid.into_values().collect())
}

pub fn snapshot(
    _req: &SnapshotRequest,
    _reg: &SnapshotRegistry,
) -> Result<SnapshotResponse, DesktopError> {
    Err(DesktopError::UnsupportedPlatform(
        "Linux AT-SPI2 snapshot is not yet implemented; use op=windows, op=screenshot, or peer_exec"
            .into(),
    ))
}

pub fn act(req: &ActRequest, _reg: &SnapshotRegistry) -> Result<ActResult, DesktopError> {
    let start = Instant::now();
    if is_wayland() {
        return Err(DesktopError::UnsupportedPlatform(
            "Wayland blocks synthetic xdotool input; use peer_exec or X11".into(),
        ));
    }
    let delivery = match req.action {
        DesktopAction::Click | DesktopAction::DoubleClick | DesktopAction::RightClick => {
            let (Some(x), Some(y)) = (req.x, req.y) else {
                return Err(DesktopError::InvalidInput(
                    "x and y required on Linux".into(),
                ));
            };
            let btn = if req.action == DesktopAction::RightClick {
                "3"
            } else {
                "1"
            };
            let repeat = if req.action == DesktopAction::DoubleClick {
                "2"
            } else {
                "1"
            };
            let out = crate::core::process::std_command("xdotool")
                .args([
                    "mousemove",
                    &x.round().to_string(),
                    &y.round().to_string(),
                    "click",
                    "--repeat",
                    repeat,
                    btn,
                ])
                .output()
                .map_err(|e| DesktopError::ActionFailed(e.to_string()))?;
            if !out.status.success() {
                return Err(DesktopError::ActionFailed("xdotool click failed".into()));
            }
            "synthetic_input"
        }
        DesktopAction::Type | DesktopAction::SetValue => {
            let text = req
                .text
                .as_deref()
                .ok_or_else(|| DesktopError::InvalidInput("text is required".into()))?;
            let out = crate::core::process::std_command("xdotool")
                .args(["type", "--clearmodifiers", "--", text])
                .output()
                .map_err(|e| DesktopError::ActionFailed(e.to_string()))?;
            if !out.status.success() {
                return Err(DesktopError::ActionFailed("xdotool type failed".into()));
            }
            "synthetic_input"
        }
        DesktopAction::Press => {
            let key = req
                .key
                .as_deref()
                .ok_or_else(|| DesktopError::InvalidInput("key is required".into()))?;
            let out = crate::core::process::std_command("xdotool")
                .args(["key", "--clearmodifiers", key])
                .output()
                .map_err(|e| DesktopError::ActionFailed(e.to_string()))?;
            if !out.status.success() {
                return Err(DesktopError::ActionFailed("xdotool key failed".into()));
            }
            "synthetic_input"
        }
        _ => {
            return Err(DesktopError::ActionUnsupported(
                "action not supported on Linux backend".into(),
            ))
        }
    };
    Ok(ActResult {
        ok: true,
        delivery: delivery.into(),
        ref_id: req.target_ref.clone(),
        elapsed_ms: start.elapsed().as_millis() as u64,
        warning: None,
    })
}

pub fn screenshot(
    req: &ScreenshotRequest,
    reg: &SnapshotRegistry,
) -> Result<ScreenshotResult, DesktopError> {
    let start = Instant::now();
    let tmp_png = std::env::temp_dir().join(format!(
        "omniget-cap-raw-{}.png",
        uuid::Uuid::new_v4().simple()
    ));
    let ok = if is_wayland() && which_exists("grim") {
        crate::core::process::std_command("grim")
            .arg(&tmp_png)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    } else if which_exists("scrot") {
        crate::core::process::std_command("scrot")
            .arg(&tmp_png)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    } else if which_exists("import") {
        crate::core::process::std_command("import")
            .args(["-window", "root"])
            .arg(&tmp_png)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    } else {
        false
    };
    if !ok || !tmp_png.is_file() {
        let _ = std::fs::remove_file(&tmp_png);
        return Err(DesktopError::CaptureFailed(
            "no Linux screenshot tool succeeded (install grim, scrot, or ImageMagick import)"
                .into(),
        ));
    }
    let raw_bytes =
        std::fs::read(&tmp_png).map_err(|e| DesktopError::CaptureFailed(e.to_string()))?;
    let _ = std::fs::remove_file(&tmp_png);
    let img = image::load_from_memory(&raw_bytes)
        .map_err(|e| DesktopError::CaptureFailed(e.to_string()))?;
    let (orig_w, orig_h) = img.dimensions();
    let max_side = req.max_side.clamp(128, 4096);
    let resized = if orig_w > max_side || orig_h > max_side {
        img.resize(max_side, max_side, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let (w, h) = resized.dimensions();
    let (ext, encoded) = super::encode_image(&resized, req.format, req.quality)?;
    let hash = format!("{:016x}", xxh3_64(&encoded));
    let changed = reg.record_frame_hash("screen:main", &hash);
    let (capture_id, out_path) = super::write_bounded_temp_capture(ext, &encoded)?;
    let base64 = if req.inline_base64 && encoded.len() <= 2 * 1024 * 1024 {
        Some(base64::engine::general_purpose::STANDARD.encode(&encoded))
    } else {
        None
    };
    Ok(ScreenshotResult {
        capture_id,
        hash,
        changed,
        width: w,
        height: h,
        original_width: orig_w,
        original_height: orig_h,
        format: ext.into(),
        bytes: encoded.len(),
        path: Some(out_path.display().to_string()),
        base64,
        window_id: req.window_id,
        app: req.app.clone(),
        bounds: None,
        elapsed_ms: start.elapsed().as_millis() as u64,
        untrusted: true,
    })
}
