use std::sync::Arc;

use axum::http::StatusCode;
use serde_json::{json, Value};

use crate::commands::common;
use crate::reporter;

use super::downloads::EnqueuePayload;
use super::ServerState;

pub const ALLOWED_COMMANDS: &[&str] = &[
    "get_settings",
    "check_ytdlp",
    "check_ffmpeg",
    "detect_platform",
    "prefetch_media_info",
    "download_from_url",
    "get_queue",
    "cancel_download",
    "remove_download",
    "tube_home",
    "tube_search",
    "tube_watch",
    "tube_channel",
    "tube_playlist",
    "tube_streams",
    "tube_streams_fallback",
    "tube_music_home",
    "tube_music_explore",
    "tube_music_search",
    "tube_music_album",
    "tube_music_artist",
    "tube_music_playlist",
    "tube_music_lyrics",
];

pub fn is_allowed(cmd: &str) -> bool {
    ALLOWED_COMMANDS.contains(&cmd)
}

pub async fn dispatch(
    state: &Arc<ServerState>,
    cmd: &str,
    args: Value,
) -> Result<Value, (StatusCode, String)> {
    if !is_allowed(cmd) {
        return Err((
            StatusCode::FORBIDDEN,
            format!("RPC_COMMAND_NOT_ALLOWED: {cmd}"),
        ));
    }

    match cmd {
        "get_settings" => Ok(json!(omniget_core::models::settings::AppSettings::default())),
        "check_ytdlp" => {
            let found = reporter::find_yt_dlp().await.ok();
            let version = omniget_core::core::dependencies::check_version("yt-dlp").await;
            Ok(json!({
                "available": found.is_some(),
                "path": found.map(|p| p.to_string_lossy().to_string()),
                "version": version,
            }))
        }
        "check_ffmpeg" => {
            let found = omniget_core::core::dependencies::find_tool("ffmpeg").await;
            let version = omniget_core::core::dependencies::check_version("ffmpeg").await;
            Ok(json!({
                "available": found.is_some(),
                "path": found.map(|p| p.to_string_lossy().to_string()),
                "version": version,
            }))
        }
        "detect_platform" => {
            let url = str_arg(&args, "url")?;
            let platform = omniget_core::platforms::Platform::from_url(&url);
            Ok(json!({ "platform": format!("{platform:?}") }))
        }
        "prefetch_media_info" => {
            let url = str_arg(&args, "url")?;
            let registry = common::core_platform_registry();
            let (platform, info) = common::resolve_media_info(&registry, &url)
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;
            Ok(json!({
                "platform": platform.name(),
                "info": info,
            }))
        }
        "download_from_url" => {
            let payload = EnqueuePayload {
                url: str_arg(&args, "url")?,
                quality: args
                    .get("quality")
                    .and_then(Value::as_u64)
                    .map(|v| v as u32),
                audio_only: args
                    .get("audioOnly")
                    .or_else(|| args.get("audio_only"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                format: args
                    .get("format")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                subs: args.get("subs").and_then(Value::as_str).map(str::to_string),
            };
            let job = state
                .downloads
                .enqueue(payload)
                .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
            Ok(json!(job))
        }
        "get_queue" => Ok(json!(state.downloads.list())),
        "cancel_download" => {
            let id = str_arg(&args, "id")?;
            Ok(json!({ "cancelled": state.downloads.cancel(&id) }))
        }
        "remove_download" => {
            let id = str_arg(&args, "id")?;
            let delete_file = args
                .get("deleteFile")
                .or_else(|| args.get("delete_file"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Ok(json!({ "removed": state.downloads.remove(&id, delete_file) }))
        }
        "tube_home" => {
            let params = opt_str(&args, "params");
            let page = state
                .tube
                .home(params.as_deref())
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
            Ok(json!(page))
        }
        "tube_search" => {
            let query = str_arg(&args, "query")?;
            let filter = opt_str(&args, "filter");
            let page = state
                .tube
                .search(&query, filter.as_deref())
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
            Ok(json!(page))
        }
        "tube_watch" => {
            let id = str_arg_any(&args, &["videoId", "video_id", "id"])?;
            let watch = state
                .tube
                .watch(&id)
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
            Ok(json!(watch))
        }
        "tube_channel" => {
            let id = str_arg_any(&args, &["channelId", "channel_id", "id"])?;
            let tab = opt_str(&args, "tab");
            let ch = state
                .tube
                .channel(&id, tab.as_deref())
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
            Ok(json!(ch))
        }
        "tube_playlist" => {
            let id = str_arg_any(&args, &["playlistId", "playlist_id", "id"])?;
            let pl = state
                .tube
                .playlist(&id)
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
            Ok(json!(pl))
        }
        "tube_streams" | "tube_streams_fallback" => {
            let id = str_arg_any(&args, &["videoId", "video_id", "id"])?;
            let music = args.get("music").and_then(Value::as_bool).unwrap_or(false);
            let streams = state
                .resolve_proxied_streams(&id, music)
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
            Ok(streams)
        }
        "tube_music_home" => {
            let params = opt_str(&args, "params");
            let page = state
                .tube
                .music_home(params.as_deref())
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
            Ok(json!(page))
        }
        "tube_music_explore" => {
            let page = state
                .tube
                .music_explore()
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
            Ok(json!(page))
        }
        "tube_music_search" => {
            let query = str_arg(&args, "query")?;
            let filter = opt_str(&args, "filter");
            let page = state
                .tube
                .music_search(&query, filter.as_deref())
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
            Ok(json!(page))
        }
        "tube_music_album" => {
            let id = str_arg_any(&args, &["browseId", "browse_id", "id"])?;
            let album = state
                .tube
                .music_album(&id)
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
            Ok(json!(album))
        }
        "tube_music_artist" => {
            let id = str_arg_any(&args, &["browseId", "browse_id", "id"])?;
            let artist = state
                .tube
                .music_artist(&id)
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
            Ok(json!(artist))
        }
        "tube_music_playlist" => {
            let id = str_arg_any(&args, &["playlistId", "playlist_id", "id"])?;
            let pl = state
                .tube
                .music_playlist(&id)
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
            Ok(json!(pl))
        }
        "tube_music_lyrics" => {
            let id = str_arg_any(&args, &["videoId", "video_id", "id"])?;
            let lyrics = state
                .tube
                .music_lyrics(&id)
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
            Ok(json!(lyrics))
        }
        _ => Err((
            StatusCode::FORBIDDEN,
            format!("RPC_COMMAND_NOT_ALLOWED: {cmd}"),
        )),
    }
}

fn str_arg(args: &Value, key: &str) -> Result<String, (StatusCode, String)> {
    args.get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| (StatusCode::BAD_REQUEST, format!("missing argument: {key}")))
}

fn str_arg_any(args: &Value, keys: &[&str]) -> Result<String, (StatusCode, String)> {
    for k in keys {
        if let Some(s) = args.get(*k).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }
    }
    Err((
        StatusCode::BAD_REQUEST,
        format!("missing argument: {}", keys.join(" | ")),
    ))
}

fn opt_str(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn denies_sensitive_desktop_commands() {
        assert!(is_allowed("tube_search"));
        assert!(is_allowed("tube_music_home"));
        assert!(is_allowed("download_from_url"));
        assert!(!is_allowed("cookies_read"));
        assert!(!is_allowed("washmybelly_call"));
        assert!(!is_allowed("pty_spawn"));
        assert!(!is_allowed("tool_mcp_root_grant"));
    }
}
