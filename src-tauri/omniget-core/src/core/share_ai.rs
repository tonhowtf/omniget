use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

const DEFAULT_MAX_FRAMES: usize = 8;
const MAX_ALLOWED_FRAMES: usize = 20;
const PARAGRAPH_WINDOW_SECS: f64 = 30.0;

#[derive(Debug, Error)]
pub enum ShareAiError {
    #[error("media file not found: {0}")]
    FileNotFound(String),
    #[error("ffmpeg unavailable")]
    FfmpegUnavailable,
    #[error("failed to extract frames: {0}")]
    FrameExtract(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("clipboard error: {0}")]
    Clipboard(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptCue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ShareMeta {
    pub title: String,
    pub source_site: String,
    pub source_url: String,
    pub description: String,
    pub duration_secs: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShareBundle {
    pub bundle_dir: String,
    pub markdown_path: String,
    pub markdown: String,
    pub frames: Vec<String>,
    pub frame_timestamps: Vec<f64>,
    pub transcript_source: Option<String>,
    pub copied_to_clipboard: bool,
}

pub fn format_clock(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn group_transcript_paragraphs(cues: &[TranscriptCue]) -> String {
    let mut out = String::new();
    let mut start: Option<f64> = None;
    let mut buf = String::new();
    for c in cues {
        let txt = c.text.trim();
        if txt.is_empty() {
            continue;
        }
        if start.is_none() {
            start = Some(c.start);
        }
        if !buf.is_empty() {
            buf.push(' ');
        }
        buf.push_str(txt);
        if c.end - start.unwrap_or(0.0) >= PARAGRAPH_WINDOW_SECS {
            out.push_str(&format!(
                "[{}] {}\n\n",
                format_clock(start.unwrap_or(0.0)),
                buf
            ));
            buf.clear();
            start = None;
        }
    }
    if !buf.is_empty() {
        out.push_str(&format!(
            "[{}] {}\n",
            format_clock(start.unwrap_or(0.0)),
            buf
        ));
    }
    out
}

pub fn select_frame_timestamps(
    duration_secs: f64,
    scene_times: &[f64],
    max_frames: usize,
) -> Vec<f64> {
    let limit = max_frames.clamp(1, MAX_ALLOWED_FRAMES);
    if duration_secs <= 0.0 {
        return vec![0.0];
    }
    let min_gap = (duration_secs / (limit as f64 * 1.5)).max(1.5);
    let mut picked: Vec<f64> = Vec::with_capacity(MAX_ALLOWED_FRAMES);

    for &t in scene_times {
        if t < 0.0 || t > duration_secs {
            continue;
        }
        if picked.iter().all(|&p| (p - t).abs() >= min_gap) {
            picked.push(t);
            if picked.len() >= limit {
                break;
            }
        }
    }

    if picked.len() < limit {
        let needed = limit - picked.len();
        for i in 0..needed {
            let frac = (i as f64 + 0.5) / (needed as f64);
            let t = (duration_secs * frac).clamp(0.0, duration_secs.max(0.0));
            if picked.iter().all(|&p| (p - t).abs() >= min_gap * 0.5) {
                picked.push(t);
            }
            if picked.len() >= limit {
                break;
            }
        }
    }

    if picked.is_empty() {
        picked.push((duration_secs * 0.1).min(duration_secs));
    }
    picked.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    picked
}

pub fn build_context_markdown(
    meta: &ShareMeta,
    transcript: Option<&str>,
    frame_timestamps: &[f64],
) -> String {
    let mut md = String::new();
    let site = if meta.source_site.trim().is_empty() {
        "local media"
    } else {
        meta.source_site.trim()
    };
    md.push_str(&format!(
        "# {}\n\n",
        if meta.title.trim().is_empty() {
            "Video Context"
        } else {
            meta.title.trim()
        }
    ));
    md.push_str(&format!(
        "This is a video from **{site}**{}. Below are its timestamped transcript and {} keyframe(s) so you can understand the video without watching it.\n\n",
        meta.duration_secs
            .map(|d| format!(" (duration {})", format_clock(d)))
            .unwrap_or_default(),
        frame_timestamps.len()
    ));
    if !meta.source_url.trim().is_empty() {
        md.push_str(&format!("- **URL:** {}\n", meta.source_url.trim()));
    }
    if !meta.description.trim().is_empty() {
        let desc: String = meta.description.trim().chars().take(600).collect();
        md.push_str(&format!("- **Description:** {}\n", desc.replace('\n', " ")));
    }

    md.push_str("\n## Transcript\n\n");
    match transcript {
        Some(t) if !t.trim().is_empty() => {
            md.push_str(t.trim());
            md.push('\n');
        }
        _ => {
            md.push_str("_(No speech transcript available for this video.)_\n");
        }
    }

    if !frame_timestamps.is_empty() {
        let labels: Vec<String> = frame_timestamps.iter().map(|&t| format_clock(t)).collect();
        md.push_str(&format!(
            "\n## Keyframes\n\nAttached images are ordered chronologically at: {}.\n",
            labels.join(", ")
        ));
    }

    md
}

pub async fn build_share_bundle(
    media_path: &Path,
    meta: ShareMeta,
    transcript: Option<String>,
    transcript_source: Option<String>,
    max_frames: Option<usize>,
    copy_to_clipboard: bool,
) -> Result<ShareBundle, ShareAiError> {
    let resolved = tokio::fs::canonicalize(media_path)
        .await
        .map_err(|_| ShareAiError::FileNotFound("unavailable input".into()))?;
    let media_path = resolved.as_path();
    if !media_path.is_absolute() || !tokio::fs::metadata(media_path).await?.is_file() {
        return Err(ShareAiError::FileNotFound(
            media_path.to_string_lossy().to_string(),
        ));
    }
    let ffmpeg = crate::core::dependencies::find_tool("ffmpeg")
        .await
        .ok_or(ShareAiError::FfmpegUnavailable)?;

    let duration_secs = match meta.duration_secs {
        Some(d) if d > 0.0 => d,
        _ => crate::core::ffmpeg::get_duration_us(media_path)
            .await
            .map(|us| us as f64 / 1_000_000.0)
            .unwrap_or(0.0),
    };

    let base_dir = crate::core::paths::app_data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("share_ai")
        .join(uuid::Uuid::new_v4().to_string());
    let frames_dir = base_dir.join("frames");
    std::fs::create_dir_all(&frames_dir)?;

    let mut scene_cmd = crate::core::process::command(&ffmpeg);
    scene_cmd
        .kill_on_drop(true)
        .args(["-nostdin", "-protocol_whitelist", "file", "-i"])
        .arg(media_path)
        .args(["-vf", "select='gt(scene,0.32)',showinfo", "-f", "null", "-"]);
    let scene_times =
        match tokio::time::timeout(std::time::Duration::from_secs(180), scene_cmd.output()).await {
            Ok(Ok(out)) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                crate::core::ffmpeg_ops::parse_scene_times(&stderr)
            }
            _ => Vec::new(),
        };

    let target_count = max_frames.unwrap_or(DEFAULT_MAX_FRAMES);
    let timestamps = select_frame_timestamps(duration_secs, &scene_times, target_count);

    let mut frame_paths = Vec::new();
    let mut extracted_timestamps = Vec::new();
    for (idx, &ts) in timestamps.iter().enumerate() {
        let out_file = frames_dir.join(format!("frame_{:02}.jpg", idx + 1));
        let mut cmd = crate::core::process::command(&ffmpeg);
        cmd.kill_on_drop(true)
            .args([
                "-nostdin",
                "-protocol_whitelist",
                "file",
                "-y",
                "-ss",
                &format!("{ts:.2}"),
                "-i",
            ])
            .arg(media_path)
            .args([
                "-frames:v",
                "1",
                "-vf",
                "scale='min(1280,iw)':-2",
                "-q:v",
                "4",
            ])
            .arg(&out_file);
        if let Ok(Ok(status)) =
            tokio::time::timeout(std::time::Duration::from_secs(30), cmd.status()).await
        {
            if status.success() && out_file.is_file() {
                frame_paths.push(out_file.to_string_lossy().to_string());
                extracted_timestamps.push(ts);
            }
        }
    }

    let mut enriched_meta = meta;
    if duration_secs > 0.0 {
        enriched_meta.duration_secs = Some(duration_secs);
    }

    let markdown =
        build_context_markdown(&enriched_meta, transcript.as_deref(), &extracted_timestamps);
    let markdown_path = base_dir.join("context.md");
    std::fs::write(&markdown_path, markdown.as_bytes())?;

    let meta_json = serde_json::json!({
        "title": enriched_meta.title,
        "source_site": enriched_meta.source_site,
        "source_url": enriched_meta.source_url,
        "duration_secs": enriched_meta.duration_secs,
        "transcript_source": transcript_source,
        "frames": frame_paths,
        "frame_timestamps": extracted_timestamps,
    });
    std::fs::write(
        base_dir.join("meta.json"),
        serde_json::to_string_pretty(&meta_json).unwrap_or_default(),
    )?;

    let copied_to_clipboard = if copy_to_clipboard {
        copy_markdown_to_clipboard(&markdown).await.is_ok()
    } else {
        false
    };

    Ok(ShareBundle {
        bundle_dir: base_dir.to_string_lossy().to_string(),
        markdown_path: markdown_path.to_string_lossy().to_string(),
        markdown,
        frames: frame_paths,
        frame_timestamps: extracted_timestamps,
        transcript_source,
        copied_to_clipboard,
    })
}

async fn copy_markdown_to_clipboard(text: &str) -> Result<(), ShareAiError> {
    let payload = text.to_string();
    crate::core::blocking::spawn_blocking(move || {
        use std::io::Write;
        #[cfg(target_os = "macos")]
        {
            let mut child = crate::core::process::std_command("pbcopy")
                .stdin(std::process::Stdio::piped())
                .spawn()
                .map_err(|e| ShareAiError::Clipboard(e.to_string()))?;
            if let Some(ref mut stdin) = child.stdin {
                stdin.write_all(payload.as_bytes())?;
            }
            let status = child.wait()?;
            if !status.success() {
                return Err(ShareAiError::Clipboard("pbcopy failed".into()));
            }
            Ok(())
        }
        #[cfg(target_os = "windows")]
        {
            let mut child = crate::core::process::std_command("clip")
                .stdin(std::process::Stdio::piped())
                .spawn()
                .map_err(|e| ShareAiError::Clipboard(e.to_string()))?;
            if let Some(ref mut stdin) = child.stdin {
                stdin.write_all(payload.as_bytes())?;
            }
            let status = child.wait()?;
            if !status.success() {
                return Err(ShareAiError::Clipboard("clip failed".into()));
            }
            Ok(())
        }
        #[cfg(target_os = "linux")]
        {
            for (bin, args) in [
                ("wl-copy", &[][..]),
                ("xclip", &["-selection", "clipboard"][..]),
                ("xsel", &["--clipboard", "--input"][..]),
            ] {
                if let Ok(mut child) = crate::core::process::std_command(bin)
                    .args(args)
                    .stdin(std::process::Stdio::piped())
                    .spawn()
                {
                    if let Some(ref mut stdin) = child.stdin {
                        let _ = stdin.write_all(payload.as_bytes());
                    }
                    if child.wait().map(|s| s.success()).unwrap_or(false) {
                        return Ok(());
                    }
                }
            }
            Err(ShareAiError::Clipboard(
                "no clipboard utility available".into(),
            ))
        }
    })
    .await
    .map_err(|e| ShareAiError::Clipboard(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_cues_into_thirty_second_paragraphs() {
        let cues = vec![
            TranscriptCue {
                start: 0.0,
                end: 12.0,
                text: "Hello everyone.".into(),
            },
            TranscriptCue {
                start: 12.5,
                end: 31.0,
                text: "Today we test bundles.".into(),
            },
            TranscriptCue {
                start: 32.0,
                end: 45.0,
                text: "Next paragraph here.".into(),
            },
        ];
        let out = group_transcript_paragraphs(&cues);
        assert!(out.contains("[0:00] Hello everyone. Today we test bundles."));
        assert!(out.contains("[0:32] Next paragraph here."));
    }

    #[test]
    fn selects_scene_and_uniform_fallback_timestamps() {
        let picked = select_frame_timestamps(120.0, &[10.0, 11.0, 55.0], 4);
        assert_eq!(picked.len(), 4);
        assert!(picked.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn builds_markdown_with_metadata_and_keyframes() {
        let md = build_context_markdown(
            &ShareMeta {
                title: "Demo Talk".into(),
                source_site: "YouTube".into(),
                source_url: "https://youtu.be/xyz".into(),
                description: "Great talk".into(),
                duration_secs: Some(95.0),
            },
            Some("[0:00] Intro text"),
            &[5.0, 45.0, 85.0],
        );
        assert!(md.contains("# Demo Talk"));
        assert!(md.contains("duration 1:35"));
        assert!(md.contains("0:05, 0:45, 1:25"));
    }
}
