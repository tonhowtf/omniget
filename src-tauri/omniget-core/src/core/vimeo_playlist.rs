use std::path::{Path, PathBuf};

use base64::Engine;
use serde::Deserialize;
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum VimeoPlaylistError {
    #[error("invalid playlist URL: {0}")]
    InvalidUrl(String),
    #[error("invalid Vimeo playlist JSON: {0}")]
    InvalidJson(String),
    #[error("no playable streams in Vimeo playlist")]
    NoStreams,
    #[error("invalid base64 init segment: {0}")]
    InvalidInitSegment(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Deserialize)]
struct VimeoPlaylist {
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    video: Vec<VimeoTrack>,
    #[serde(default)]
    audio: Vec<VimeoTrack>,
}

#[derive(Debug, Deserialize)]
struct VimeoTrack {
    id: String,
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    init_segment: String,
    #[serde(default)]
    codecs: String,
    #[serde(default)]
    bitrate: u64,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    frame_rate: f64,
    #[serde(default)]
    segments: Vec<VimeoSegment>,
}

#[derive(Debug, Deserialize)]
struct VimeoSegment {
    url: String,
    #[serde(default)]
    start: f64,
    #[serde(default)]
    end: f64,
}

#[derive(Debug, Clone)]
pub struct ConvertedVimeoPlaylist {
    pub master_m3u8: PathBuf,
    pub video_tracks: usize,
    pub audio_tracks: usize,
}

pub fn is_vimeo_playlist_json_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    let path = parsed.path().to_ascii_lowercase();
    let is_json = path.ends_with("/playlist.json") || path.ends_with("/master.json");
    if !is_json {
        return false;
    }
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    host.contains("vimeocdn.com") || host.contains("vimeo.com") || path.contains("/v2/playlist/")
}

pub fn convert_vimeo_playlist_json(
    playlist_url: &str,
    json_body: &str,
    out_dir: &Path,
) -> Result<ConvertedVimeoPlaylist, VimeoPlaylistError> {
    let root_url =
        Url::parse(playlist_url).map_err(|e| VimeoPlaylistError::InvalidUrl(e.to_string()))?;
    let parsed: VimeoPlaylist = serde_json::from_str(json_body)
        .map_err(|e| VimeoPlaylistError::InvalidJson(e.to_string()))?;

    if parsed.video.is_empty() && parsed.audio.is_empty() {
        return Err(VimeoPlaylistError::NoStreams);
    }

    std::fs::create_dir_all(out_dir)?;
    let clip_base = resolve_base(&root_url, &parsed.base_url)?;

    let mut master = String::from("#EXTM3U\n#EXT-X-VERSION:7\n");
    let has_audio = !parsed.audio.is_empty();

    let mut audio_tracks = 0usize;
    for (idx, track) in parsed.audio.iter().enumerate() {
        if track.segments.is_empty() {
            continue;
        }
        let media_name = format!("audio_{}.m3u8", idx);
        write_track_m3u8(
            &clip_base,
            track,
            out_dir,
            &format!("audio_{}", idx),
            &media_name,
        )?;
        let default_flag = if audio_tracks == 0 { "YES" } else { "NO" };
        let name = if track.bitrate > 0 {
            format!("{}kbps", track.bitrate / 1000)
        } else {
            format!("Audio {}", idx + 1)
        };
        master.push_str(&format!(
            "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"audio\",NAME=\"{}\",DEFAULT={},AUTOSELECT=YES,URI=\"{}\"\n",
            name, default_flag, media_name
        ));
        audio_tracks += 1;
    }

    let mut video_tracks = 0usize;
    for (idx, track) in parsed.video.iter().enumerate() {
        if track.segments.is_empty() {
            continue;
        }
        let media_name = format!("video_{}.m3u8", idx);
        write_track_m3u8(
            &clip_base,
            track,
            out_dir,
            &format!("video_{}", idx),
            &media_name,
        )?;
        let mut attrs = vec![format!("BANDWIDTH={}", track.bitrate.max(1))];
        if track.width > 0 && track.height > 0 {
            attrs.push(format!("RESOLUTION={}x{}", track.width, track.height));
        }
        if track.frame_rate > 0.0 {
            attrs.push(format!("FRAME-RATE={:.3}", track.frame_rate));
        }
        if !track.codecs.is_empty() {
            attrs.push(format!("CODECS=\"{}\"", track.codecs));
        }
        if has_audio && audio_tracks > 0 {
            attrs.push("AUDIO=\"audio\"".to_string());
        }
        master.push_str(&format!(
            "#EXT-X-STREAM-INF:{}\n{}\n",
            attrs.join(","),
            media_name
        ));
        video_tracks += 1;
    }

    if video_tracks == 0 && audio_tracks == 0 {
        return Err(VimeoPlaylistError::NoStreams);
    }

    let master_path = out_dir.join("master.m3u8");
    std::fs::write(&master_path, master)?;
    Ok(ConvertedVimeoPlaylist {
        master_m3u8: master_path,
        video_tracks,
        audio_tracks,
    })
}

fn write_track_m3u8(
    clip_base: &Url,
    track: &VimeoTrack,
    out_dir: &Path,
    prefix: &str,
    m3u8_name: &str,
) -> Result<(), VimeoPlaylistError> {
    let track_base = resolve_base(clip_base, &track.base_url)?;
    let max_dur = track
        .segments
        .iter()
        .map(|s| (s.end - s.start).max(1.0))
        .fold(1.0_f64, f64::max)
        .ceil() as u64;

    let mut m3u8 = format!(
        "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{}\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-MEDIA-SEQUENCE:0\n",
        max_dur.max(1)
    );

    if !track.init_segment.trim().is_empty() {
        let init_bytes = base64::engine::general_purpose::STANDARD
            .decode(track.init_segment.trim())
            .map_err(|e| VimeoPlaylistError::InvalidInitSegment(format!("{}: {}", track.id, e)))?;
        let init_name = format!("{}_init.mp4", prefix);
        std::fs::write(out_dir.join(&init_name), init_bytes)?;
        m3u8.push_str(&format!("#EXT-X-MAP:URI=\"{}\"\n", init_name));
    }

    for seg in &track.segments {
        let dur = (seg.end - seg.start).max(0.001);
        let seg_url = track_base
            .join(&seg.url)
            .map_err(|e| VimeoPlaylistError::InvalidUrl(e.to_string()))?;
        m3u8.push_str(&format!("#EXTINF:{:.3},\n{}\n", dur, seg_url));
    }
    m3u8.push_str("#EXT-X-ENDLIST\n");
    std::fs::write(out_dir.join(m3u8_name), m3u8)?;
    Ok(())
}

fn resolve_base(parent: &Url, rel: &str) -> Result<Url, VimeoPlaylistError> {
    if rel.trim().is_empty() {
        return Ok(parent.clone());
    }
    parent
        .join(rel)
        .map_err(|e| VimeoPlaylistError::InvalidUrl(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_vimeo_playlist_json_urls() {
        assert!(is_vimeo_playlist_json_url(
            "https://skyfire.vimeocdn.com/v2/playlist/av/primary/playlist.json?omit=av1"
        ));
        assert!(is_vimeo_playlist_json_url(
            "https://123vod-adaptive.akamaized.net/v2/playlist/abc/master.json"
        ));
        assert!(!is_vimeo_playlist_json_url(
            "https://example.com/api/data.json"
        ));
    }

    #[test]
    fn converts_vimeo_json_with_init_segment_to_master_and_media_m3u8() {
        let init_b64 =
            base64::engine::general_purpose::STANDARD.encode(b"\x00\x00\x00\x18ftypiso5");
        let payload = serde_json::json!({
            "base_url": "../../",
            "video": [{
                "id": "v1",
                "base_url": "video/1080p/",
                "init_segment": init_b64,
                "codecs": "avc1.640028",
                "bitrate": 4500000,
                "width": 1920,
                "height": 1080,
                "frame_rate": 30.0,
                "segments": [
                    { "url": "seg-1.m4s", "start": 0.0, "end": 6.0 },
                    { "url": "seg-2.m4s", "start": 6.0, "end": 12.0 }
                ]
            }],
            "audio": [{
                "id": "a1",
                "base_url": "audio/high/",
                "init_segment": init_b64,
                "bitrate": 128000,
                "segments": [
                    { "url": "a-1.m4s", "start": 0.0, "end": 6.0 }
                ]
            }]
        })
        .to_string();

        let dir = tempfile::tempdir().unwrap();
        let out = convert_vimeo_playlist_json(
            "https://skyfire.vimeocdn.com/exp/v2/playlist/playlist.json",
            &payload,
            dir.path(),
        )
        .unwrap();

        assert_eq!(out.video_tracks, 1);
        assert_eq!(out.audio_tracks, 1);
        let master = std::fs::read_to_string(&out.master_m3u8).unwrap();
        assert!(master.contains("RESOLUTION=1920x1080"));
        assert!(master.contains("AUDIO=\"audio\""));
        let video_m3u8 = std::fs::read_to_string(dir.path().join("video_0.m3u8")).unwrap();
        assert!(video_m3u8.contains("#EXT-X-MAP:URI=\"video_0_init.mp4\""));
        assert!(video_m3u8.contains("https://skyfire.vimeocdn.com/exp/video/1080p/seg-1.m4s"));
        assert!(dir.path().join("video_0_init.mp4").exists());
    }
}
