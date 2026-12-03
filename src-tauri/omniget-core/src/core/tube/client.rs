use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;

use super::innertube::{self, ClientDef};
use super::model::{
    AlbumPage, ArtistPage, ChannelPage, Format, FormatKind, Lyrics, Page, PlaylistPage, Thumb,
    WatchInfo,
};
use super::parse::{music as pm, web};
use super::player::{self, PickPrefs, Playability, RawCaption};

const VISITOR_TTL: Duration = Duration::from_secs(6 * 3600);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeadlessStreams {
    pub video_id: String,
    pub title: Option<String>,
    pub author: Option<String>,
    pub channel_id: Option<String>,
    pub duration_s: u32,
    pub is_live: bool,
    pub hls_url: Option<String>,
    pub thumbs: Vec<Thumb>,
    pub audio: Option<Format>,
    pub video: Option<Format>,
    pub muxed: Option<Format>,
    pub formats: Vec<Format>,
    pub captions: Vec<RawCaption>,
    pub client_used: String,
}

pub struct TubeClient {
    http: reqwest::Client,
    hl: String,
    gl: String,
    visitor: Mutex<Option<(String, Instant)>>,
}

impl TubeClient {
    pub fn new(hl: impl Into<String>, gl: impl Into<String>) -> Self {
        let http = crate::core::http_client::apply_global_proxy(
            reqwest::Client::builder()
                .user_agent(concat!(
                    "OmniGet/",
                    env!("CARGO_PKG_VERSION"),
                    " (https://github.com/tonhowtf/omniget)"
                ))
                .gzip(true)
                .brotli(true)
                .timeout(Duration::from_secs(20))
                .connect_timeout(Duration::from_secs(10)),
        )
        .build()
        .unwrap_or_default();
        Self {
            http,
            hl: hl.into(),
            gl: gl.into(),
            visitor: Mutex::new(None),
        }
    }

    pub fn from_language(lang: &str) -> Self {
        let (hl, gl) = locale_from_lang(lang);
        Self::new(hl, gl)
    }

    async fn visitor_data(&self) -> Option<String> {
        let mut guard = self.visitor.lock().await;
        if let Some((ref v, at)) = *guard {
            if at.elapsed() < VISITOR_TTL {
                return Some(v.clone());
            }
        }
        let resp = self
            .http
            .get("https://www.youtube.com/sw.js_data")
            .send()
            .await
            .ok()?;
        let body = resp.text().await.ok()?;
        let parsed = innertube::parse_visitor_data_swjs(&body)?;
        *guard = Some((parsed.clone(), Instant::now()));
        Some(parsed)
    }

    async fn post(
        &self,
        client_def: &ClientDef,
        endpoint: &str,
        body: Value,
    ) -> Result<Value, String> {
        let visitor = self.visitor_data().await;
        let url = innertube::endpoint_url(client_def, endpoint);
        let mut req = self.http.post(&url).json(&body);
        for (k, v) in innertube::headers(client_def, visitor.as_deref()) {
            req = req.header(k, v);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("innertube request failed: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!(
                "innertube {endpoint} returned HTTP {}",
                status.as_u16()
            ));
        }
        resp.json::<Value>()
            .await
            .map_err(|e| format!("innertube json decode failed: {e}"))
    }

    async fn web_call(
        &self,
        endpoint: &str,
        build: impl FnOnce(&ClientDef, Option<&str>, &str, &str) -> Value,
    ) -> Result<Value, String> {
        let c = innertube::client("WEB").ok_or_else(|| "missing WEB client".to_string())?;
        let visitor = self.visitor_data().await;
        let body = build(&c, visitor.as_deref(), &self.hl, &self.gl);
        self.post(&c, endpoint, body).await
    }

    async fn music_call(
        &self,
        endpoint: &str,
        build: impl FnOnce(&ClientDef, Option<&str>, &str, &str) -> Value,
    ) -> Result<Value, String> {
        let c =
            innertube::client("WEB_REMIX").ok_or_else(|| "missing WEB_REMIX client".to_string())?;
        let visitor = self.visitor_data().await;
        let body = build(&c, visitor.as_deref(), &self.hl, &self.gl);
        self.post(&c, endpoint, body).await
    }

    pub async fn home(&self, params: Option<&str>) -> Result<Page, String> {
        let json = self
            .web_call("browse", |c, v, hl, gl| {
                innertube::browse_body(c, v, hl, gl, "FEwhat_to_watch", params)
            })
            .await?;
        Ok(web::home(&json))
    }

    pub async fn search(&self, query: &str, filter: Option<&str>) -> Result<Page, String> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Page::default());
        }
        let params = filter.and_then(innertube::search_params);
        let json = self
            .web_call("search", |c, v, hl, gl| {
                innertube::search_body(c, v, hl, gl, query, params)
            })
            .await?;
        Ok(web::search(&json))
    }

    pub async fn continuation(&self, token: &str, music: bool) -> Result<Page, String> {
        if music {
            let json = self
                .music_call("browse", |c, v, hl, gl| {
                    innertube::continuation_body(c, v, hl, gl, token)
                })
                .await?;
            Ok(pm::music_continuation(&json))
        } else {
            let json = self
                .web_call("browse", |c, v, hl, gl| {
                    innertube::continuation_body(c, v, hl, gl, token)
                })
                .await?;
            Ok(web::continuation(&json))
        }
    }

    pub async fn watch(&self, video_id: &str) -> Result<WatchInfo, String> {
        let id = normalize_video_id(video_id).ok_or_else(|| "invalid video id".to_string())?;
        let json = self
            .web_call("next", |c, v, hl, gl| {
                innertube::next_body(c, v, hl, gl, Some(&id), None, None, None)
            })
            .await?;
        Ok(web::watch(&json))
    }

    pub async fn channel(
        &self,
        channel_id: &str,
        tab: Option<&str>,
    ) -> Result<ChannelPage, String> {
        let browse_id = channel_id.trim();
        if !is_channel_id(browse_id) {
            return Err("channel id must be a 24-character UC... id".to_string());
        }
        let params = tab.and_then(innertube::channel_tab_params);
        let json = self
            .web_call("browse", |c, v, hl, gl| {
                innertube::browse_body(c, v, hl, gl, browse_id, params)
            })
            .await?;
        Ok(web::channel(&json))
    }

    pub async fn playlist(&self, playlist_id: &str) -> Result<PlaylistPage, String> {
        let browse_id = normalize_playlist_id(playlist_id);
        let json = self
            .web_call("browse", |c, v, hl, gl| {
                innertube::browse_body(c, v, hl, gl, &browse_id, None)
            })
            .await?;
        Ok(web::playlist(&json))
    }

    pub async fn streams(&self, video_id: &str, music: bool) -> Result<HeadlessStreams, String> {
        let id = normalize_video_id(video_id).ok_or_else(|| "invalid video id".to_string())?;
        let ladder = if music {
            innertube::MUSIC_PLAYER_LADDER
        } else {
            innertube::PLAYER_LADDER
        };
        let mut last_err = String::from("no innertube player clients available");
        for name in ladder {
            let Some(client_def) = innertube::client(name) else {
                continue;
            };
            let visitor = self.visitor_data().await;
            let body = innertube::player_body(
                &client_def,
                visitor.as_deref(),
                &self.hl,
                &self.gl,
                &id,
                None,
            );
            let json = match self.post(&client_def, "player", body).await {
                Ok(v) => v,
                Err(e) => {
                    last_err = format!("{name}: {e}");
                    continue;
                }
            };
            let parsed = player::parse_player(&json);
            if parsed.playability != Playability::Ok {
                last_err = format!("{name}: {:?}", parsed.playability);
                continue;
            }
            let clean: Vec<Format> = parsed
                .formats
                .into_iter()
                .filter(|f| player::url_is_clean(&f.url))
                .collect();
            if clean.is_empty() && parsed.hls_url.is_none() {
                last_err = format!("{name}: no playable direct formats");
                continue;
            }
            let (audio, video, muxed) = select_best_streams(&clean);
            return Ok(HeadlessStreams {
                video_id: id,
                title: parsed.title,
                author: parsed.author,
                channel_id: parsed.channel_id,
                duration_s: parsed.duration_s,
                is_live: parsed.is_live,
                hls_url: parsed.hls_url,
                thumbs: parsed.thumbs,
                audio,
                video,
                muxed,
                formats: clean,
                captions: parsed.captions,
                client_used: (*name).to_string(),
            });
        }
        Err(last_err)
    }

    pub async fn music_home(&self, params: Option<&str>) -> Result<Page, String> {
        let json = self
            .music_call("browse", |c, v, hl, gl| {
                innertube::browse_body(c, v, hl, gl, "FEmusic_home", params)
            })
            .await?;
        Ok(pm::music_home(&json))
    }

    pub async fn music_explore(&self) -> Result<Page, String> {
        let json = self
            .music_call("browse", |c, v, hl, gl| {
                innertube::browse_body(c, v, hl, gl, "FEmusic_explore", None)
            })
            .await?;
        Ok(pm::music_browse(&json))
    }

    pub async fn music_search(&self, query: &str, filter: Option<&str>) -> Result<Page, String> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Page::default());
        }
        let params = filter.and_then(innertube::music_search_params);
        let json = self
            .music_call("search", |c, v, hl, gl| {
                innertube::search_body(c, v, hl, gl, query, params)
            })
            .await?;
        Ok(pm::music_search(&json))
    }

    pub async fn music_album(&self, browse_id: &str) -> Result<AlbumPage, String> {
        let json = self
            .music_call("browse", |c, v, hl, gl| {
                innertube::browse_body(c, v, hl, gl, browse_id, None)
            })
            .await?;
        Ok(pm::music_album(&json, browse_id))
    }

    pub async fn music_artist(&self, browse_id: &str) -> Result<ArtistPage, String> {
        let json = self
            .music_call("browse", |c, v, hl, gl| {
                innertube::browse_body(c, v, hl, gl, browse_id, None)
            })
            .await?;
        Ok(pm::music_artist(&json, browse_id))
    }

    pub async fn music_playlist(&self, playlist_id: &str) -> Result<PlaylistPage, String> {
        let browse_id = normalize_playlist_id(playlist_id);
        let json = self
            .music_call("browse", |c, v, hl, gl| {
                innertube::browse_body(c, v, hl, gl, &browse_id, None)
            })
            .await?;
        Ok(pm::music_playlist(&json, &browse_id))
    }

    pub async fn music_lyrics(&self, video_id: &str) -> Result<Option<Lyrics>, String> {
        let id = normalize_video_id(video_id).ok_or_else(|| "invalid video id".to_string())?;
        let next = self
            .music_call("next", |c, v, hl, gl| {
                innertube::next_body(c, v, hl, gl, Some(&id), None, None, None)
            })
            .await?;
        let Some(lyrics_id) = extract_lyrics_browse_id(&next) else {
            return Ok(None);
        };
        let browse = self
            .music_call("browse", |c, v, hl, gl| {
                innertube::browse_body(c, v, hl, gl, &lyrics_id, None)
            })
            .await?;
        Ok(pm::music_lyrics(&browse))
    }
}

pub fn normalize_video_id(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.len() == 11
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Some(trimmed.to_string());
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host == "youtu.be" {
        let seg = parsed.path_segments()?.next()?;
        return normalize_video_id(seg);
    }
    if host.ends_with("youtube.com") {
        if let Some((_, v)) = parsed.query_pairs().find(|(k, _)| k == "v") {
            return normalize_video_id(&v);
        }
        let mut segs = parsed.path_segments()?;
        if let Some(first) = segs.next() {
            if matches!(first, "shorts" | "embed" | "live" | "v") {
                if let Some(id) = segs.next() {
                    return normalize_video_id(id);
                }
            }
        }
    }
    None
}

pub fn normalize_playlist_id(id: &str) -> String {
    let trimmed = id.trim();
    if trimmed.starts_with("VL") {
        trimmed.to_string()
    } else {
        format!("VL{trimmed}")
    }
}

pub fn is_channel_id(id: &str) -> bool {
    id.len() == 24 && id.starts_with("UC")
}

pub fn locale_from_lang(lang: &str) -> (String, String) {
    let lang = lang.trim().replace('_', "-");
    let mut parts = lang.split('-');
    let primary = parts.next().unwrap_or("").to_ascii_lowercase();
    let region = parts
        .find(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_alphabetic()))
        .map(|p| p.to_ascii_uppercase());
    if primary.is_empty() {
        return ("en".into(), "US".into());
    }
    let gl = region.clone().unwrap_or_else(|| {
        match primary.as_str() {
            "en" => "US",
            "pt" => "BR",
            "ja" => "JP",
            "ko" => "KR",
            "zh" => "CN",
            "uk" => "UA",
            "cs" => "CZ",
            "el" => "GR",
            "sv" => "SE",
            "da" => "DK",
            "he" => "IL",
            "hi" => "IN",
            "vi" => "VN",
            "ar" => "SA",
            other if other.len() == 2 => return other.to_ascii_uppercase(),
            _ => "US",
        }
        .to_string()
    });
    let hl = match (primary.as_str(), region.as_deref()) {
        ("zh", Some(r)) => format!("zh-{r}"),
        _ => primary,
    };
    (hl, gl)
}

pub fn extract_lyrics_browse_id(next_json: &Value) -> Option<String> {
    let tabs = next_json.pointer(
        "/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs",
    )?.as_array()?;
    for tab in tabs {
        let browse_id = tab
            .pointer("/tabRenderer/endpoint/browseEndpoint/browseId")?
            .as_str();
        if let Some(id) = browse_id {
            if id.starts_with("MPLYt") {
                return Some(id.to_string());
            }
        }
    }
    None
}

pub fn select_best_streams(formats: &[Format]) -> (Option<Format>, Option<Format>, Option<Format>) {
    let prefs = PickPrefs {
        max_height: Some(1080),
        ..PickPrefs::default()
    };
    let audio = player::pick_audio(formats, &prefs).cloned();
    let video = player::pick_video(formats, &prefs).cloned();
    let muxed = formats
        .iter()
        .filter(|f| f.kind == FormatKind::Muxed)
        .max_by_key(|f| (f.height.unwrap_or(0), f.bitrate))
        .cloned();
    (audio, video, muxed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalizes_video_ids_and_urls() {
        assert_eq!(
            normalize_video_id("dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            normalize_video_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            normalize_video_id("https://music.youtube.com/watch?v=dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            normalize_video_id("https://youtu.be/dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            normalize_video_id("https://www.youtube.com/shorts/dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(normalize_video_id("not a video!"), None);
        assert_eq!(normalize_video_id("short"), None);
    }

    #[test]
    fn normalizes_playlist_ids() {
        assert_eq!(normalize_playlist_id("PL123"), "VLPL123");
        assert_eq!(normalize_playlist_id("VLPL123"), "VLPL123");
    }

    #[test]
    fn parses_locales() {
        assert_eq!(locale_from_lang("pt-BR"), ("pt".into(), "BR".into()));
        assert_eq!(locale_from_lang("pt"), ("pt".into(), "BR".into()));
        assert_eq!(locale_from_lang("en-GB"), ("en".into(), "GB".into()));
        assert_eq!(locale_from_lang(""), ("en".into(), "US".into()));
    }

    #[test]
    fn extracts_lyrics_browse_id() {
        let next = json!({
            "contents": {
                "singleColumnMusicWatchNextResultsRenderer": {
                    "tabbedRenderer": {
                        "watchNextTabbedResultsRenderer": {
                            "tabs": [
                                {"tabRenderer": {"endpoint": {"browseEndpoint": {"browseId": "FEmusic_next"}}}},
                                {"tabRenderer": {"endpoint": {"browseEndpoint": {"browseId": "MPLYt_abc123"}}}}
                            ]
                        }
                    }
                }
            }
        });
        assert_eq!(
            extract_lyrics_browse_id(&next).as_deref(),
            Some("MPLYt_abc123")
        );
    }

    #[test]
    fn selects_best_muxed_and_adaptive_streams() {
        let formats = vec![
            Format {
                itag: 18,
                url: "https://example.com/360.mp4".into(),
                mime: "video/mp4".into(),
                codecs: "avc1".into(),
                kind: FormatKind::Muxed,
                width: Some(640),
                height: Some(360),
                fps: Some(30),
                bitrate: 500_000,
                quality_label: Some("360p".into()),
                audio_lang: None,
                audio_name: None,
                audio_default: false,
                auto_dubbed: false,
                hdr: false,
                drc: false,
                content_length: Some(1000),
                init_range: None,
                index_range: None,
            },
            Format {
                itag: 251,
                url: "https://example.com/audio.webm".into(),
                mime: "audio/webm".into(),
                codecs: "opus".into(),
                kind: FormatKind::Audio,
                width: None,
                height: None,
                fps: None,
                bitrate: 160_000,
                quality_label: None,
                audio_lang: None,
                audio_name: None,
                audio_default: true,
                auto_dubbed: false,
                hdr: false,
                drc: false,
                content_length: Some(500),
                init_range: None,
                index_range: None,
            },
        ];
        let (audio, _video, muxed) = select_best_streams(&formats);
        assert_eq!(audio.map(|f| f.itag), Some(251));
        assert_eq!(muxed.map(|f| f.itag), Some(18));
    }
}
