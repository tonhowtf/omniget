use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use omniget_core::core::desktop::screen::{self, Display};
use tokio::sync::Mutex;

use crate::proto::Quality;

const PROBE: Duration = Duration::from_secs(12);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    pub max_side: u32,
    pub fps: u32,
    pub kbps: u32,
    pub jpeg: u8,
}

pub fn preset(quality: Quality) -> Preset {
    match quality {
        Quality::Best => Preset {
            max_side: 3840,
            fps: 60,
            kbps: 30_000,
            jpeg: 90,
        },
        Quality::Balanced => Preset {
            max_side: 1920,
            fps: 60,
            kbps: 12_000,
            jpeg: 78,
        },
        Quality::Fast => Preset {
            max_side: 1280,
            fps: 30,
            kbps: 4_000,
            jpeg: 60,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Duplication { adapter: u32, output: u32 },
    Gdi,
    AvFoundation,
    X11,
}

pub fn sources(display: &Display) -> Vec<Source> {
    if cfg!(target_os = "windows") {
        screen::duplication_route(display)
            .map(|(adapter, output)| Source::Duplication { adapter, output })
            .into_iter()
            .chain([Source::Gdi])
            .collect()
    } else if cfg!(target_os = "macos") {
        vec![Source::AvFoundation]
    } else {
        vec![Source::X11]
    }
}

fn encoders() -> &'static [&'static str] {
    if cfg!(target_os = "windows") {
        &["h264_nvenc", "h264_amf", "h264_qsv", "h264_mf", "libx264"]
    } else if cfg!(target_os = "macos") {
        &["h264_videotoolbox", "libx264"]
    } else {
        &["h264_nvenc", "libx264"]
    }
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_string()).collect()
}

fn encoder_args(encoder: &str, preset: Preset) -> Vec<String> {
    let target = format!("{}k", preset.kbps);
    let peak = format!("{}k", preset.kbps * 2);
    let mut args = strings(&["-c:v", encoder]);
    args.extend(match encoder {
        "h264_nvenc" => strings(&[
            "-preset",
            "p3",
            "-tune",
            "ull",
            "-zerolatency",
            "1",
            "-rc",
            "vbr",
            "-cq",
            "21",
            "-rc-lookahead",
            "0",
            "-delay",
            "0",
            "-forced-idr",
            "1",
        ]),
        "h264_amf" => strings(&[
            "-usage",
            "ultralowlatency",
            "-latency",
            "1",
            "-rc",
            "vbr_latency",
            "-async_depth",
            "1",
        ]),
        "h264_qsv" => strings(&[
            "-preset",
            "veryfast",
            "-look_ahead",
            "0",
            "-low_delay_brc",
            "1",
            "-async_depth",
            "1",
        ]),
        "h264_mf" => strings(&["-hw_encoding", "1", "-scenario", "display_remoting"]),
        "h264_videotoolbox" => strings(&["-realtime", "1", "-prio_speed", "1"]),
        _ => strings(&["-preset", "ultrafast", "-tune", "zerolatency", "-crf", "21"]),
    });
    if encoder != "libx264" {
        args.extend(["-b:v".into(), target]);
    }
    args.extend(["-maxrate".into(), peak.clone(), "-bufsize".into(), peak]);
    args.extend(strings(&["-bf", "0"]));
    args.extend(["-g".into(), (preset.fps * 2).to_string()]);
    args
}

fn source_args(source: Source, display: &Display, fps: u32, size: (u32, u32)) -> Vec<String> {
    let (width, height) = size;
    let picture = if (width, height) == (display.width, display.height) {
        "format=nv12".to_string()
    } else {
        format!("scale={width}:{height}:flags=fast_bilinear,format=nv12")
    };
    // WHY: the chosen graphics card reaches only filters written here, not a lavfi input.
    if let Source::Duplication { adapter, output } = source {
        return vec![
            "-init_hw_device".into(),
            format!("d3d11va=screen:{adapter}"),
            "-filter_hw_device".into(),
            "screen".into(),
            "-filter_complex".into(),
            format!(
                "ddagrab=output_idx={output}:framerate={fps}:draw_mouse=0,hwdownload,format=bgra,{picture}"
            ),
        ];
    }
    let mut args = strings(&[
        "-fflags",
        "nobuffer",
        "-flags",
        "low_delay",
        "-probesize",
        "32",
        "-analyzeduration",
        "0",
    ]);
    args.extend(match source {
        Source::Duplication { .. } => Vec::new(),
        Source::Gdi => vec![
            "-f".into(),
            "gdigrab".into(),
            "-framerate".into(),
            fps.min(30).to_string(),
            "-draw_mouse".into(),
            "0".into(),
            "-offset_x".into(),
            (display.bounds.x as i64).to_string(),
            "-offset_y".into(),
            (display.bounds.y as i64).to_string(),
            "-video_size".into(),
            format!("{}x{}", display.width & !1, display.height & !1),
            "-i".into(),
            "desktop".into(),
        ],
        Source::AvFoundation => vec![
            "-f".into(),
            "avfoundation".into(),
            "-capture_cursor".into(),
            "0".into(),
            "-framerate".into(),
            fps.to_string(),
            "-pixel_format".into(),
            "nv12".into(),
            "-i".into(),
            format!("Capture screen {}:none", display.handle & 0xFFFF_FFFF),
            "-fps_mode".into(),
            "passthrough".into(),
        ],
        Source::X11 => vec![
            "-f".into(),
            "x11grab".into(),
            "-draw_mouse".into(),
            "0".into(),
            "-framerate".into(),
            fps.to_string(),
            "-video_size".into(),
            format!("{}x{}", display.width & !1, display.height & !1),
            "-i".into(),
            format!(
                "{}+{},{}",
                std::env::var("DISPLAY").unwrap_or_else(|_| ":0".into()),
                display.bounds.x as i64,
                display.bounds.y as i64
            ),
        ],
    });
    args.extend(["-vf".into(), picture]);
    args
}

pub fn capture_args(
    source: Source,
    encoder: &str,
    display: &Display,
    preset: Preset,
) -> Vec<String> {
    let mut args = strings(&["-hide_banner", "-nostdin", "-loglevel", "error"]);
    args.extend(source_args(
        source,
        display,
        preset.fps,
        display.fit(preset.max_side),
    ));
    args.extend(encoder_args(encoder, preset));
    args.extend(strings(&[
        "-an",
        "-f",
        "flv",
        "-flvflags",
        "no_duration_filesize",
        "-flush_packets",
        "1",
        "pipe:1",
    ]));
    args
}

async fn works(ffmpeg: &Path, encoder: &str) -> bool {
    let mut command = omniget_core::core::process::command(ffmpeg);
    command
        .args([
            "-hide_banner",
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=black:size=1280x720:rate=30",
            "-frames:v",
            "4",
            "-pix_fmt",
            "nv12",
        ])
        .args(encoder_args(encoder, preset(Quality::Fast)))
        .args(["-f", "null", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    matches!(
        tokio::time::timeout(PROBE, command.status()).await,
        Ok(Ok(status)) if status.success()
    )
}

pub async fn encoder_for(ffmpeg: &Path) -> Option<&'static str> {
    static KNOWN: OnceLock<Mutex<HashMap<PathBuf, Option<&'static str>>>> = OnceLock::new();
    let mut known = KNOWN.get_or_init(Mutex::default).lock().await;
    if let Some(found) = known.get(ffmpeg) {
        return *found;
    }
    let mut found = None;
    for encoder in encoders() {
        if works(ffmpeg, encoder).await {
            found = Some(*encoder);
            break;
        }
    }
    tracing::info!("[link] video encoder: {}", found.unwrap_or("none"));
    known.insert(ffmpeg.to_path_buf(), found);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use omniget_core::core::desktop::types::Rect;

    fn display() -> Display {
        Display {
            index: 1,
            name: "second".into(),
            bounds: Rect {
                x: -1920.0,
                y: 40.0,
                w: 2560.0,
                h: 1440.0,
            },
            width: 2560,
            height: 1440,
            scale: 1.0,
            primary: false,
            handle: (77 << 32) | 1,
        }
    }

    fn line(source: Source, encoder: &str, quality: Quality) -> String {
        capture_args(source, encoder, &display(), preset(quality)).join(" ")
    }

    #[test]
    fn duplication_uses_the_card_that_owns_the_screen() {
        let source = Source::Duplication {
            adapter: 1,
            output: 0,
        };
        let line = line(source, "h264_nvenc", Quality::Balanced);
        assert!(line.contains("-init_hw_device d3d11va=screen:1 -filter_hw_device screen"));
        assert!(line.contains("-filter_complex ddagrab=output_idx=0:framerate=60"));
        assert!(line.contains(
            "hwdownload,format=bgra,scale=1920:1080:flags=fast_bilinear,format=nv12 -c:v"
        ));
        for only_for_inputs in [" -i ", " -vf ", "-probesize", "-fflags"] {
            assert!(!line.contains(only_for_inputs), "{only_for_inputs}");
        }
    }

    #[test]
    fn the_slow_path_grabs_only_the_chosen_screen() {
        let line = line(Source::Gdi, "libx264", Quality::Best);
        assert!(line.contains("-offset_x -1920 -offset_y 40 -video_size 2560x1440"));
        assert!(line.contains("-vf format=nv12"));
        assert!(line.contains("-crf 21"));
        assert!(!line.contains("-b:v"));
    }

    #[test]
    fn every_encoder_avoids_frames_that_wait_for_the_future() {
        for encoder in ["h264_nvenc", "h264_amf", "h264_qsv", "h264_mf", "libx264"] {
            let line = line(Source::AvFoundation, encoder, Quality::Fast);
            assert!(line.contains("-bf 0"), "{encoder}");
            assert!(line.contains("-g 60"), "{encoder}");
            assert!(line.contains("Capture screen 1:none"), "{encoder}");
        }
    }
}
