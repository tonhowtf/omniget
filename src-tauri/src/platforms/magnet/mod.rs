mod leftovers;

use omniget_core::models::progress::ProgressUpdate;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use librqbit::{api::TorrentIdOrHash, AddTorrent, AddTorrentOptions, Session, SessionOptions};
use tokio::sync::mpsc;

use crate::models::media::{DownloadOptions, DownloadResult, MediaInfo, MediaType, VideoQuality};
use crate::platforms::traits::PlatformDownloader;

type SharedSession = Arc<tokio::sync::Mutex<Option<Arc<Session>>>>;

pub struct MagnetDownloader {
    session: SharedSession,
    session_output_dir: Arc<tokio::sync::Mutex<Option<PathBuf>>>,
}

impl MagnetDownloader {
    pub fn new(session: SharedSession) -> Self {
        Self {
            session,
            session_output_dir: Arc::new(tokio::sync::Mutex::new(None)),
        }
    }
}

fn folder_for_torrent(session_dir: &Path, listed_dir: &Path, output_dir: &Path) -> PathBuf {
    match listed_dir.strip_prefix(session_dir) {
        Ok(sub_folder) if !sub_folder.as_os_str().is_empty() => output_dir.join(sub_folder),
        _ => output_dir.to_path_buf(),
    }
}

async fn remove_files_left_out(
    torrent: &librqbit::ManagedTorrent,
    folder: Option<PathBuf>,
    named_folder: &Path,
    output_dir: &Path,
    started: std::time::SystemTime,
) {
    let Some(chosen) = torrent.only_files() else {
        return;
    };
    let folder = folder.unwrap_or_else(|| {
        let folder = if named_folder.is_dir() {
            named_folder
        } else {
            output_dir
        };
        folder.to_path_buf()
    });
    let Ok((entries, piece_len)) = torrent.with_metadata(|meta| {
        let entries: Vec<_> = meta
            .file_infos
            .iter()
            .map(|f| leftovers::TorrentEntry {
                path: f.relative_filename.clone(),
                len: f.len,
            })
            .collect();
        (entries, u64::from(meta.info.piece_length))
    }) else {
        return;
    };
    let _ = tokio::task::spawn_blocking(move || {
        leftovers::remove(&folder, &entries, &chosen, piece_len, started)
    })
    .await;
}

pub async fn open_session(
    output_dir: PathBuf,
    listen_port: u16,
    upnp: bool,
) -> anyhow::Result<Arc<Session>> {
    let make_opts = |disable_dht_persistence: bool, disable_dht: bool| SessionOptions {
        listen_port_range: Some(listen_port..listen_port.saturating_add(10)),
        disable_dht,
        disable_dht_persistence,
        enable_upnp_port_forwarding: upnp,
        ..Default::default()
    };
    match Session::new_with_opts(output_dir.clone(), make_opts(false, false)).await {
        Ok(s) => return Ok(s),
        Err(e) => tracing::warn!(
            "[magnet] persistent DHT init failed ({}); retrying without DHT persistence",
            e
        ),
    }
    match Session::new_with_opts(output_dir.clone(), make_opts(true, false)).await {
        Ok(s) => return Ok(s),
        Err(e) => tracing::warn!(
            "[magnet] DHT init failed ({}); retrying with DHT disabled (trackers/PEX only)",
            e
        ),
    }
    Session::new_with_opts(output_dir, make_opts(true, true)).await
}

fn torrent_progress(stats: &librqbit::TorrentStats) -> Option<ProgressUpdate> {
    use librqbit::TorrentStatsState;

    match stats.state {
        // WHY: During initialization librqbit reports disk bytes checked, not data received.
        TorrentStatsState::Initializing => {
            let mut update = ProgressUpdate::rich(0.0, None, None, Some(0.0), None).indeterminate();
            update.phase = Some("checking_files".to_string());
            return Some(update);
        }
        TorrentStatsState::Paused | TorrentStatsState::Error => return None,
        TorrentStatsState::Live => {}
    }
    let total = stats.total_bytes;
    let downloaded = stats.progress_bytes;
    let (speed, peers) = stats
        .live
        .as_ref()
        .map(|live| {
            (
                live.download_speed.mbps * 1024.0 * 1024.0,
                Some(live.snapshot.peer_stats.live as u32),
            )
        })
        .unwrap_or((0.0, None));
    let mut update = if total == 0 {
        ProgressUpdate::rich(0.0, Some(downloaded), None, Some(speed), None).indeterminate()
    } else {
        let pct = (downloaded as f64 / total as f64) * 100.0;
        ProgressUpdate::rich(pct, Some(downloaded), Some(total), Some(speed), None)
    };
    update.peers = peers;
    Some(update)
}

#[async_trait]
impl PlatformDownloader for MagnetDownloader {
    fn name(&self) -> &str {
        "magnet"
    }

    fn can_handle(&self, url: &str) -> bool {
        url.starts_with("magnet:")
            || omniget_core::platforms::is_bare_info_hash(url)
            || url.ends_with(".torrent")
    }

    async fn get_media_info(&self, url: &str) -> anyhow::Result<MediaInfo> {
        let normalized_url = if omniget_core::platforms::is_bare_info_hash(url) {
            format!("magnet:?xt=urn:btih:{}", url.trim())
        } else {
            url.to_string()
        };
        let url = normalized_url.as_str();
        let mut title = "Torrent Download".to_string();

        if url.starts_with("magnet:") {
            if let Ok(parsed_url) = url::Url::parse(url) {
                for (key, value) in parsed_url.query_pairs() {
                    if key == "dn" {
                        title = value.to_string();
                        break;
                    }
                }
            }
        } else if url.ends_with(".torrent") {
            if let Some(stem) = Path::new(url).file_stem() {
                title = stem.to_string_lossy().into_owned();
            }
        }

        Ok(MediaInfo {
            title,
            author: "BitTorrent".to_string(),
            platform: "magnet".to_string(),
            duration_seconds: None,
            thumbnail_url: None,
            available_qualities: vec![VideoQuality {
                label: "Original".to_string(),
                width: 0,
                height: 0,
                url: url.to_string(),
                format: "torrent".to_string(),
            }],
            media_type: MediaType::Video,
            file_size_bytes: None,
        })
    }

    async fn download(
        &self,
        info: &MediaInfo,
        opts: &DownloadOptions,
        progress: mpsc::Sender<ProgressUpdate>,
    ) -> anyhow::Result<DownloadResult> {
        let mut owned = None;
        tokio::select! {
            biased;
            _ = opts.cancel_token.cancelled() => {}
            result = self.transfer(info, opts, progress, &mut owned) => return result,
        }
        if let Some((session, id)) = owned {
            if let Err(e) = session.delete(TorrentIdOrHash::Id(id), false).await {
                tracing::warn!("[magnet] failed to stop torrent id={} on cancel: {}", id, e);
            }
        }
        anyhow::bail!("Download cancelled")
    }
}

impl MagnetDownloader {
    async fn transfer(
        &self,
        info: &MediaInfo,
        opts: &DownloadOptions,
        progress: mpsc::Sender<ProgressUpdate>,
        owned: &mut Option<(Arc<Session>, usize)>,
    ) -> anyhow::Result<DownloadResult> {
        let _ = progress
            .send(ProgressUpdate::percent(0.0).indeterminate())
            .await;

        let url = match info.available_qualities.first() {
            Some(q) => &q.url,
            None => anyhow::bail!("No URL found in MediaInfo"),
        };

        let output_dir = &opts.output_dir;

        let (session, session_dir) = {
            let mut guard = self.session.lock().await;
            let mut dir_guard = self.session_output_dir.lock().await;
            let existing = match (&*guard, &*dir_guard) {
                (Some(session), Some(dir)) => Some((session.clone(), dir.clone())),
                _ => None,
            };
            if let Some(existing) = existing {
                tracing::info!("[magnet] reusing existing session");
                existing
            } else {
                let listen_port = opts.torrent_listen_port.unwrap_or(6881).min(65525);
                tracing::info!(
                    "[magnet] creating shared session, port: {}, output: {}",
                    listen_port,
                    output_dir.display()
                );
                let cancel_rx = opts.cancel_token.clone();
                let output_pb: PathBuf = output_dir.into();
                let s = tokio::select! {
                    result = open_session(output_pb, listen_port, opts.torrent_upnp) => {
                        result.map_err(|e| anyhow::anyhow!("Failed to initialize torrent session: {}", e))?
                    }
                    _ = cancel_rx.cancelled() => {
                        anyhow::bail!("Download cancelled during session creation");
                    }
                };
                *guard = Some(s.clone());
                *dir_guard = Some(output_dir.clone());
                (s, output_dir.clone())
            }
        };

        let add_torrent = if url.starts_with("magnet:")
            || url.starts_with("http://")
            || url.starts_with("https://")
        {
            AddTorrent::from_url(url)
        } else {
            let path = Path::new(url);
            if path.extension().is_some_and(|e| e == "torrent") && path.exists() {
                let bytes = tokio::fs::read(path)
                    .await
                    .map_err(|e| anyhow::anyhow!("Failed to read .torrent file: {}", e))?;
                AddTorrent::from_bytes(bytes)
            } else {
                AddTorrent::from_url(url)
            }
        };
        let only_files = opts
            .torrent_files
            .as_ref()
            .filter(|v| !v.is_empty())
            .cloned();
        if let Some(sel) = &only_files {
            tracing::info!("[magnet] selective download: {} file(s)", sel.len());
        }
        let trackers = if opts.torrent_auto_trackers {
            let tracker_client =
                crate::core::http_client::apply_global_proxy(reqwest::Client::builder())
                    .timeout(std::time::Duration::from_secs(6))
                    .build()
                    .ok();
            let list = match tracker_client {
                Some(ref c) => crate::core::trackers::extra_trackers_async(c).await,
                None => crate::core::trackers::extra_trackers(),
            };
            tracing::info!("[magnet] injecting {} public trackers", list.len());
            Some(list)
        } else {
            None
        };
        let mut torrent_opts = AddTorrentOptions {
            overwrite: true,
            only_files: only_files.clone(),
            trackers: trackers.clone(),
            ..Default::default()
        };
        let add_torrent = if *output_dir == session_dir {
            add_torrent
        } else {
            let list_opts = AddTorrentOptions {
                list_only: true,
                only_files,
                trackers,
                ..Default::default()
            };
            let listed = match session.add_torrent(add_torrent, Some(list_opts)).await {
                Ok(librqbit::AddTorrentResponse::ListOnly(listed)) => listed,
                Ok(_) => anyhow::bail!("Failed to read torrent metadata"),
                Err(e) => anyhow::bail!("Failed to add torrent: {}", e),
            };
            torrent_opts.output_folder = Some(
                folder_for_torrent(&session_dir, &listed.output_folder, output_dir)
                    .to_string_lossy()
                    .into_owned(),
            );
            torrent_opts.initial_peers = Some(listed.seen_peers);
            AddTorrent::from_bytes(listed.torrent_bytes)
        };

        let torrent_folder = torrent_opts.output_folder.clone().map(PathBuf::from);
        let started = std::time::SystemTime::now();
        tracing::info!("[magnet] adding torrent, output: {}", output_dir.display());
        let (torrent_id, managed_torrent) =
            match session.add_torrent(add_torrent, Some(torrent_opts)).await {
                Ok(resp) => match resp {
                    librqbit::AddTorrentResponse::Added(id, handle) => {
                        // WHY: Record ownership before awaiting the queue slot or progress channel.
                        *owned = Some((session.clone(), id));
                        (id, handle)
                    }
                    librqbit::AddTorrentResponse::AlreadyManaged(id, handle) => (id, handle),
                    librqbit::AddTorrentResponse::ListOnly(_) => {
                        anyhow::bail!("Torrent was added in list-only mode");
                    }
                },
                Err(e) => anyhow::bail!("Failed to add torrent: {}", e),
            };

        tracing::info!(
            "[magnet] torrent added (id={}), waiting for download...",
            torrent_id
        );

        if let Some(slot) = &opts.torrent_id_slot {
            *slot.lock().await = owned.as_ref().map(|(_, id)| *id);
        }

        let completion = managed_torrent.wait_until_completed();
        tokio::pin!(completion);

        loop {
            tokio::select! {
                _ = tokio::time::sleep(std::time::Duration::from_millis(500)) => {
                    let stats = managed_torrent.stats();
                    let Some(update) = torrent_progress(&stats) else {
                        continue;
                    };
                    let _ = progress.send(update).await;
                    if stats.finished {
                        tracing::info!("[magnet] download complete from stats (id={})", torrent_id);
                        break;
                    }
                }
                res = &mut completion => {
                    if let Err(e) = res {
                        anyhow::bail!("Torrent download failed: {}", e);
                    }
                    let _ = progress.send(ProgressUpdate::percent(100.0)).await;
                    tracing::info!("[magnet] download complete (id={})", torrent_id);
                    break;
                }
            }
        }

        let (total_size, torrent_name) = managed_torrent
            .with_metadata(|meta| {
                let size = meta
                    .info
                    .iter_file_lengths()
                    .ok()
                    .map(|iter| iter.sum::<u64>())
                    .unwrap_or_else(|| meta.file_infos.iter().map(|f| f.len).sum());
                let name = meta
                    .info
                    .name
                    .as_ref()
                    .map(|n| String::from_utf8_lossy(n.as_ref()).to_string())
                    .unwrap_or_default();
                (size, name)
            })
            .unwrap_or((0, String::new()));

        let file_path = if torrent_name.is_empty() {
            output_dir.clone()
        } else {
            output_dir.join(&torrent_name)
        };

        if owned.is_some() {
            remove_files_left_out(
                &managed_torrent,
                torrent_folder,
                &file_path,
                output_dir,
                started,
            )
            .await;
        }

        let seeding = if owned.is_none() {
            None
        } else if opts.torrent_stop_seeding {
            if let Err(e) = session.delete(TorrentIdOrHash::Id(torrent_id), false).await {
                tracing::warn!("[magnet] failed to stop seeding id={}: {}", torrent_id, e);
            }
            None
        } else {
            let ratio_limit = opts.torrent_seed_ratio_limit;
            let time_limit_min = opts.torrent_seed_time_limit_minutes;
            if ratio_limit > 0.0 || time_limit_min > 0 {
                let mon_session = session.clone();
                let mon_handle = managed_torrent.clone();
                let downloaded_baseline = total_size.max(1);
                tokio::spawn(async move {
                    let started = std::time::Instant::now();
                    let time_cap = if time_limit_min > 0 {
                        Some(std::time::Duration::from_secs(
                            time_limit_min.saturating_mul(60),
                        ))
                    } else {
                        None
                    };
                    loop {
                        tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                        if mon_session.get(TorrentIdOrHash::Id(torrent_id)).is_none() {
                            break;
                        }
                        let time_exceeded = time_cap.is_some_and(|cap| started.elapsed() >= cap);
                        let stats = mon_handle.stats();
                        let ratio_exceeded = ratio_limit > 0.0
                            && (stats.uploaded_bytes as f64 / downloaded_baseline as f64)
                                >= ratio_limit;
                        if time_exceeded || ratio_exceeded {
                            tracing::info!(
                                "[magnet] seeding limit reached for id={} (time={}, ratio={}), stopping",
                                torrent_id,
                                time_exceeded,
                                ratio_exceeded
                            );
                            let _ = mon_session
                                .delete(TorrentIdOrHash::Id(torrent_id), false)
                                .await;
                            break;
                        }
                    }
                });
            }
            Some(torrent_id)
        };

        Ok(DownloadResult {
            file_path,
            file_size_bytes: total_size,
            duration_seconds: 0.0,
            torrent_id: seeding,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offline_options(dir: &Path) -> DownloadOptions {
        DownloadOptions {
            output_dir: dir.to_path_buf(),
            cancel_token: Default::default(),
            torrent_id_slot: Some(Default::default()),
            quality: None,
            filename_template: None,
            download_subtitles: false,
            include_auto_subtitles: false,
            download_mode: None,
            audio_format: None,
            format_id: None,
            referer: None,
            extra_headers: None,
            page_url: None,
            user_agent: None,
            concurrent_fragments: 1,
            ytdlp_path: None,
            torrent_listen_port: None,
            custom_ytdlp_args: None,
            torrent_files: None,
            torrent_auto_trackers: false,
            torrent_upnp: false,
            torrent_stop_seeding: false,
            playlist_number_files: false,
            pause_flag: None,
            conflict_policy: None,
            preserve_last_modified: false,
            torrent_seed_ratio_limit: 0.0,
            torrent_seed_time_limit_minutes: 0,
        }
    }

    #[tokio::test]
    async fn cancellation_interrupts_waiting_for_a_shared_session() {
        let dir = tempfile::tempdir().unwrap();
        let opts = offline_options(dir.path());
        let downloader = MagnetDownloader::new(Default::default());
        let _locked = downloader.session.lock().await;
        let info = downloader.get_media_info("fixture.torrent").await.unwrap();
        let (tx, mut rx) = mpsc::channel(1);
        let cancel = async {
            rx.recv().await.unwrap();
            opts.cancel_token.cancel();
        };
        let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(3), async {
            tokio::join!(downloader.download(&info, &opts, tx), cancel)
        })
        .await
        .unwrap();
        assert!(result.unwrap_err().to_string().contains("cancelled"));
    }

    #[tokio::test]
    async fn cancellation_removes_only_our_torrent_and_keeps_local_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sample.bin");
        std::fs::write(&file, b"data").unwrap();
        let torrent = librqbit::create_torrent(&file, Default::default())
            .await
            .unwrap();
        let source = dir.path().join("sample.torrent");
        std::fs::write(&source, torrent.as_bytes().unwrap()).unwrap();
        // WHY: A partial file and no peers keep this download pending until cancellation.
        std::fs::write(&file, b"keep").unwrap();
        let session = Session::new_with_opts(
            dir.path().to_path_buf(),
            SessionOptions {
                disable_dht: true,
                disable_dht_persistence: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let downloader = MagnetDownloader::new(Default::default());
        *downloader.session.lock().await = Some(session.clone());
        *downloader.session_output_dir.lock().await = Some(dir.path().to_path_buf());
        let info = downloader
            .get_media_info(source.to_str().unwrap())
            .await
            .unwrap();
        for existing in [false, true] {
            if existing {
                let options = AddTorrentOptions {
                    paused: true,
                    overwrite: true,
                    ..Default::default()
                };
                session
                    .add_torrent(
                        AddTorrent::from_bytes(torrent.as_bytes().unwrap()),
                        Some(options),
                    )
                    .await
                    .unwrap();
            }
            let opts = offline_options(dir.path());
            let slot = opts.torrent_id_slot.as_ref().unwrap();
            *slot.lock().await = Some(usize::MAX);
            let (tx, _rx) = mpsc::channel(4);
            let cancel = async {
                while *slot.lock().await == Some(usize::MAX) {
                    tokio::task::yield_now().await;
                }
                opts.cancel_token.cancel();
            };
            let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
                tokio::join!(downloader.download(&info, &opts, tx), cancel)
            })
            .await
            .unwrap();
            assert!(result.unwrap_err().to_string().contains("cancelled"));
            assert_eq!(slot.lock().await.is_some(), !existing);
            assert_eq!(
                session.with_torrents(|items| items.count()),
                usize::from(existing)
            );
            assert_eq!(std::fs::read(&file).unwrap(), b"keep");
        }
    }

    #[tokio::test]
    async fn torrent_detection_and_titles_do_not_require_a_local_file() {
        let downloader = MagnetDownloader::new(Default::default());
        for (input, expected) in [
            ("fixture/Some Album.torrent", "Some Album"),
            ("https://example.invalid/Album.torrent", "Album"),
        ] {
            assert!(downloader.can_handle(input));
            let info = downloader.get_media_info(input).await.unwrap();
            assert_eq!(info.title, expected);
        }
        assert!(downloader.can_handle("magnet:?dn=Example"));
        assert!(downloader.can_handle(&"a".repeat(40)));
        assert!(!downloader.can_handle("fixture/Some Album.mp4"));
    }

    fn snapshot(
        state: librqbit::TorrentStatsState,
        bytes: u64,
        total: u64,
    ) -> librqbit::TorrentStats {
        librqbit::TorrentStats {
            state,
            progress_bytes: bytes,
            total_bytes: total,
            finished: false,
            uploaded_bytes: 0,
            error: None,
            file_progress: Vec::new(),
            live: None,
        }
    }

    #[test]
    fn checking_existing_files_is_not_download_progress() {
        use librqbit::TorrentStatsState::{Initializing, Live};
        for checked in [960, 1000] {
            let update = torrent_progress(&snapshot(Initializing, checked, 1000)).unwrap();
            assert_eq!(update.phase.as_deref(), Some("checking_files"));
            assert_eq!(update.percent_value(), None);
            assert_eq!(update.downloaded_bytes, None);
            assert_eq!(update.total_bytes, None);
            assert_eq!(update.eta_seconds, None);
            assert_eq!(update.speed_bps, Some(0.0));
        }
        let mut stats = snapshot(Live, 25, 500);
        let live = stats.live.get_or_insert_default();
        live.download_speed.mbps = 1.25;
        live.snapshot.peer_stats.live = 3;
        let update = torrent_progress(&stats).unwrap();
        assert_eq!(update.percent_value(), Some(5.0));
        assert_eq!(update.downloaded_bytes, Some(25));
        assert_eq!(update.total_bytes, Some(500));
        assert_eq!(update.speed_bps, Some(1_310_720.0));
        assert_eq!(update.peers, Some(3));
    }

    #[test]
    fn pending_or_inactive_torrents_never_report_a_known_percentage() {
        use librqbit::TorrentStatsState::{Error, Live, Paused};
        for state in [Paused, Error] {
            assert!(torrent_progress(&snapshot(state, 20, 100)).is_none());
        }
        let update = torrent_progress(&snapshot(Live, 0, 0)).unwrap();
        assert_eq!(update.percent_value(), None);
        assert_eq!(update.total_bytes, None);
    }

    #[test]
    fn a_single_file_torrent_lands_in_the_folder_the_user_picked() {
        assert_eq!(
            folder_for_torrent(
                Path::new("/first"),
                Path::new("/first"),
                Path::new("/second")
            ),
            PathBuf::from("/second")
        );
    }

    #[test]
    fn a_multi_file_torrent_keeps_its_own_folder_inside_the_one_picked() {
        assert_eq!(
            folder_for_torrent(
                Path::new("/first"),
                Path::new("/first/Some Album"),
                Path::new("/second")
            ),
            Path::new("/second").join("Some Album")
        );
    }
}
