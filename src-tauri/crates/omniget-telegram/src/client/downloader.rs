use async_trait::async_trait;
use grammers_client::types::Peer;
use tokio::sync::mpsc;

use super::auth::TelegramSessionHandle;
use omniget_core::models::media::{
    DownloadOptions, DownloadResult, MediaInfo, MediaType, VideoQuality,
};
use omniget_core::models::settings::default_filename_template;
use omniget_core::platforms::traits::PlatformDownloader;

pub struct TelegramDownloader {
    session: TelegramSessionHandle,
}

impl TelegramDownloader {
    pub fn new(session: TelegramSessionHandle) -> Self {
        Self { session }
    }

    fn parse_tme_url(url: &str) -> Option<(String, Option<i32>)> {
        let parsed = url::Url::parse(url).ok()?;
        let host = parsed.host_str()?.to_lowercase();
        if host != "t.me" && !host.ends_with("telegram.me") && !host.ends_with("telegram.org") {
            return None;
        }
        let segments: Vec<&str> = parsed.path_segments()?.filter(|s| !s.is_empty()).collect();

        if segments.is_empty() {
            return None;
        }

        if segments.len() >= 2 {
            if segments[0] == "c" && segments.len() >= 3 {
                let channel = format!("c/{}", segments[1]);
                let msg_id = segments[2].parse::<i32>().ok();
                return Some((channel, msg_id));
            }
            let username = segments[0].to_string();
            let msg_id = segments[1].parse::<i32>().ok();
            return Some((username, msg_id));
        }

        let first = segments[0];
        if !["joinchat", "addstickers", "login", "share"].contains(&first) {
            return Some((first.to_string(), None));
        }

        None
    }
}

#[async_trait]
impl PlatformDownloader for TelegramDownloader {
    fn name(&self) -> &str {
        "telegram"
    }

    fn can_handle(&self, url: &str) -> bool {
        Self::parse_tme_url(url).is_some()
    }

    async fn get_media_info(&self, url: &str) -> anyhow::Result<MediaInfo> {
        let (username, msg_id) =
            Self::parse_tme_url(url).ok_or_else(|| anyhow::anyhow!("Invalid Telegram URL"))?;

        let msg_id = msg_id.ok_or_else(|| {
            anyhow::anyhow!("URL must point to a specific message (e.g., t.me/channel/123)")
        })?;

        let guard = self.session.lock().await;
        let client = guard
            .client
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Not authenticated to Telegram"))?
            .clone();
        drop(guard);

        let peer = if username.starts_with("c/") {
            let id_str = username.strip_prefix("c/").unwrap();
            let channel_id: i64 = id_str
                .parse()
                .map_err(|_| anyhow::anyhow!("Invalid channel ID"))?;
            use grammers_client::session::defs::{PeerAuth, PeerId, PeerRef};
            let peer_ref = PeerRef {
                id: PeerId::channel(channel_id),
                auth: PeerAuth::default(),
            };
            client
                .resolve_peer(peer_ref)
                .await
                .map_err(|e| anyhow::anyhow!("Cannot resolve channel: {}", e))?
        } else {
            client
                .resolve_username(&username)
                .await
                .map_err(|e| anyhow::anyhow!("Cannot resolve username: {}", e))?
                .ok_or_else(|| anyhow::anyhow!("Channel @{} not found", username))?
        };

        let messages = client
            .get_messages_by_id(&peer, &[msg_id])
            .await
            .map_err(|e| anyhow::anyhow!("Cannot fetch message: {}", e))?;

        let message = messages
            .into_iter()
            .next()
            .flatten()
            .ok_or_else(|| anyhow::anyhow!("Message {} not found", msg_id))?;

        let media = message
            .media()
            .ok_or_else(|| anyhow::anyhow!("Message has no downloadable media"))?;

        let (file_name, _file_size, media_type, format) = match &media {
            grammers_client::types::Media::Photo(photo) => {
                let name = format!("photo_{}", photo.id());
                let size = photo.size().max(0) as u64;
                (name, size, MediaType::Photo, "jpg".to_string())
            }
            grammers_client::types::Media::Document(doc) => {
                let raw_name = doc.name().to_string();
                let name = if raw_name.is_empty() {
                    format!("file_{}", doc.id())
                } else {
                    raw_name
                        .rsplit_once('.')
                        .map(|(n, _)| n.to_string())
                        .unwrap_or(raw_name.clone())
                };
                let size = doc.size().max(0) as u64;
                let (mt, fmt) = match doc.mime_type() {
                    Some(m) if m.starts_with("video/") => (MediaType::Video, "mp4".to_string()),
                    Some(m) if m.starts_with("audio/") => (MediaType::Audio, "mp3".to_string()),
                    Some(m) if m.starts_with("image/") => (MediaType::Photo, "jpg".to_string()),
                    _ => {
                        let ext = raw_name
                            .rsplit_once('.')
                            .map(|(_, e)| e.to_string())
                            .unwrap_or_else(|| "bin".to_string());
                        (MediaType::Video, ext)
                    }
                };
                (name, size, mt, fmt)
            }
            _ => return Err(anyhow::anyhow!("Unsupported media type")),
        };

        let channel_name = peer.name().unwrap_or("Telegram").to_string();

        Ok(MediaInfo {
            title: file_name,
            author: channel_name,
            platform: "telegram".to_string(),
            duration_seconds: None,
            thumbnail_url: None,
            available_qualities: vec![VideoQuality {
                label: "original".to_string(),
                width: 0,
                height: 0,
                url: format!("tg://{}:{}", username, msg_id),
                format,
            }],
            media_type,
            file_size_bytes: None,
        })
    }

    async fn download(
        &self,
        info: &MediaInfo,
        opts: &DownloadOptions,
        progress: mpsc::Sender<omniget_core::models::progress::ProgressUpdate>,
    ) -> anyhow::Result<DownloadResult> {
        let (percent_tx, mut percent_rx) = mpsc::channel::<f64>(32);
        let forward = progress.clone();
        tokio::spawn(async move {
            while let Some(pct) = percent_rx.recv().await {
                let _ = forward
                    .send(omniget_core::models::progress::ProgressUpdate::percent(pct))
                    .await;
            }
        });
        let progress = percent_tx;
        let _t = std::time::Instant::now();
        let quality = info
            .available_qualities
            .first()
            .ok_or_else(|| anyhow::anyhow!("No quality available"))?;

        let tg_ref = quality
            .url
            .strip_prefix("tg://")
            .ok_or_else(|| anyhow::anyhow!("Invalid internal reference"))?;
        let (username, msg_id_str) = tg_ref
            .rsplit_once(':')
            .ok_or_else(|| anyhow::anyhow!("Invalid internal reference format"))?;
        let msg_id: i32 = msg_id_str.parse()?;
        tracing::info!("[tg-dl] download: username={}, msg_id={}", username, msg_id);

        let guard = self.session.lock().await;
        let client = guard
            .client
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Not authenticated to Telegram"))?
            .clone();
        drop(guard);

        let peer = if username.starts_with("c/") {
            let id_str = username.strip_prefix("c/").unwrap();
            let channel_id: i64 = id_str.parse()?;
            use grammers_client::session::defs::{PeerAuth, PeerId, PeerRef};
            let peer_ref = PeerRef {
                id: PeerId::channel(channel_id),
                auth: PeerAuth::default(),
            };
            client
                .resolve_peer(peer_ref)
                .await
                .map_err(|e| anyhow::anyhow!("Cannot resolve channel: {}", e))?
        } else {
            client
                .resolve_username(username)
                .await
                .map_err(|e| anyhow::anyhow!("Cannot resolve username: {}", e))?
                .ok_or_else(|| anyhow::anyhow!("Channel not found"))?
        };

        let is_channel = matches!(&peer, Peer::Channel(_));
        use grammers_client::session::defs::PeerRef;
        let (bare_id, peer_access_hash) =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let peer_ref = PeerRef::from(peer);
                (peer_ref.id.bare_id(), peer_ref.auth.hash())
            }))
            .map_err(|_| anyhow::anyhow!("Peer has an unsupported ID"))?;

        let use_prefix = opts
            .filename_template
            .as_deref()
            .is_none_or(|t| t == default_filename_template());
        let prefix = if use_prefix { "omniget-" } else { "" };
        let filename = format!(
            "{}{}.{}",
            prefix,
            sanitize_filename::sanitize(&info.title),
            quality.format
        );
        let output_path = opts.output_dir.join(&filename);
        std::fs::create_dir_all(&opts.output_dir)?;

        let tmp_path = std::path::PathBuf::from(format!("{}.tmp", output_path.display()));
        const MAX_REF_RETRIES: u32 = 2;

        for ref_attempt in 0..=MAX_REF_RETRIES {
            let (raw_media, _msg_date) = super::parallel_download::fetch_raw_media(
                &client,
                bare_id,
                peer_access_hash,
                is_channel,
                msg_id,
            )
            .await?;

            let media = super::parallel_download::media_to_location(&raw_media)
                .ok_or_else(|| anyhow::anyhow!("Unsupported media type for download"))?;

            if ref_attempt == 0 {
                tracing::info!("[tg-dl] download: size={}, dc={}", media.size, media.dc_id);
            }

            let result = super::parallel_download::download_file(
                &client,
                &media,
                &tmp_path,
                progress.clone(),
                &opts.cancel_token,
            )
            .await;

            match result {
                Ok(size) => {
                    let output_path =
                        super::template::rename_without_overwriting(&tmp_path, &output_path)?;
                    let _ = progress.send(100.0).await;
                    tracing::info!(
                        "[tg-dl] download completed in {:?}, {} bytes",
                        _t.elapsed(),
                        size
                    );
                    return Ok(DownloadResult {
                        file_path: output_path,
                        file_size_bytes: size,
                        duration_seconds: 0.0,
                        torrent_id: None,
                    });
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp_path);
                    let err_str = e.to_string().to_lowercase();
                    if err_str.contains("file_reference") && ref_attempt < MAX_REF_RETRIES {
                        tracing::warn!(
                            "[tg-dl] FILE_REFERENCE expired, re-fetching ({}/{})",
                            ref_attempt + 1,
                            MAX_REF_RETRIES
                        );
                        continue;
                    }
                    return Err(e);
                }
            }
        }

        unreachable!()
    }
}
