use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use async_trait::async_trait;
use rustls::ClientConfig;
use suppaftp::tokio::{AsyncRustlsConnector, AsyncRustlsFtpStream};
use suppaftp::types::FileType;
use suppaftp::Mode;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

use crate::models::media::{DownloadOptions, DownloadResult, MediaInfo, MediaType, VideoQuality};
use crate::models::progress::ProgressUpdate;
use crate::platforms::traits::PlatformDownloader;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const STEP_TIMEOUT: Duration = Duration::from_secs(30);
const IDLE_TIMEOUT: Duration = Duration::from_secs(120);
const CHUNK_SIZE: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedFtpUrl {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub remote_path: String,
    pub filename: String,
}

pub fn parse_ftp_url(raw: &str) -> Result<ParsedFtpUrl> {
    let parsed = url::Url::parse(raw.trim()).map_err(|e| anyhow!("Invalid FTP URL: {e}"))?;
    let secure = match parsed.scheme() {
        "ftp" => false,
        "ftps" => true,
        other => return Err(anyhow!("Unsupported scheme for FTP downloader: {other}")),
    };
    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| anyhow!("FTP URL has no host"))?
        .to_string();
    let port = parsed.port().unwrap_or(21);
    let user = if parsed.username().is_empty() {
        "anonymous".to_string()
    } else {
        urlencoding::decode(parsed.username())
            .map(|c| c.into_owned())
            .unwrap_or_else(|_| parsed.username().to_string())
    };
    let password = match parsed.password() {
        Some(p) => urlencoding::decode(p)
            .map(|c| c.into_owned())
            .unwrap_or_else(|_| p.to_string()),
        None if parsed.username().is_empty() => "anonymous@".to_string(),
        None => String::new(),
    };
    let raw_path = parsed.path();
    let remote_path = urlencoding::decode(raw_path)
        .map(|c| c.into_owned())
        .unwrap_or_else(|_| raw_path.to_string());
    if remote_path.is_empty() || remote_path == "/" || remote_path.ends_with('/') {
        return Err(anyhow!("FTP URL must point to a file, not a directory"));
    }
    let last_segment = remote_path
        .rsplit('/')
        .find(|s| !s.is_empty())
        .unwrap_or("download.bin");
    let filename = sanitize_filename::sanitize(last_segment);
    let filename = if filename.is_empty() {
        "download.bin".to_string()
    } else {
        filename
    };

    Ok(ParsedFtpUrl {
        secure,
        host,
        port,
        user,
        password,
        remote_path,
        filename,
    })
}

pub fn is_ftp_file_url(url_str: &str) -> bool {
    parse_ftp_url(url_str).is_ok()
}

pub struct FtpDownloader;

impl Default for FtpDownloader {
    fn default() -> Self {
        Self::new()
    }
}

impl FtpDownloader {
    pub fn new() -> Self {
        Self
    }
}

async fn connect_ftp(target: &ParsedFtpUrl) -> Result<AsyncRustlsFtpStream> {
    let addr = format!("{}:{}", target.host, target.port);
    let resolved = tokio::time::timeout(CONNECT_TIMEOUT, tokio::net::lookup_host(&addr))
        .await
        .map_err(|_| anyhow!("Timed out resolving FTP host {}", target.host))?
        .map_err(|e| anyhow!("Failed to resolve FTP host {}: {e}", target.host))?
        .next()
        .ok_or_else(|| anyhow!("No address resolved for FTP host {}", target.host))?;

    let mut stream = AsyncRustlsFtpStream::connect_timeout(resolved, CONNECT_TIMEOUT)
        .await
        .map_err(|e| anyhow!("FTP connection failed: {e}"))?;

    if target.secure {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| anyhow!("TLS configuration error: {e}"))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let connector =
            AsyncRustlsConnector::from(tokio_rustls::TlsConnector::from(Arc::new(config)));
        stream = stream
            .into_secure(connector, &target.host)
            .await
            .map_err(|e| anyhow!("FTPS TLS handshake failed: {e}"))?;
    }

    tokio::time::timeout(STEP_TIMEOUT, stream.login(&target.user, &target.password))
        .await
        .map_err(|_| anyhow!("FTP login timed out"))?
        .map_err(|e| anyhow!("FTP login failed: {e}"))?;

    stream.set_passive_nat_workaround(true);
    if resolved.is_ipv6() {
        stream.set_mode(Mode::ExtendedPassive);
    }

    tokio::time::timeout(STEP_TIMEOUT, stream.transfer_type(FileType::Binary))
        .await
        .map_err(|_| anyhow!("FTP TYPE I timed out"))?
        .map_err(|e| anyhow!("FTP binary mode failed: {e}"))?;

    Ok(stream)
}

fn part_path_for(output_path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.part", output_path.display()))
}

#[async_trait]
impl PlatformDownloader for FtpDownloader {
    fn name(&self) -> &str {
        "ftp"
    }

    fn can_handle(&self, url: &str) -> bool {
        is_ftp_file_url(url)
    }

    async fn get_media_info(&self, url: &str) -> Result<MediaInfo> {
        let target = parse_ftp_url(url)?;
        let size = match connect_ftp(&target).await {
            Ok(mut stream) => {
                let sz = tokio::time::timeout(STEP_TIMEOUT, stream.size(&target.remote_path))
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .map(|n| n as u64);
                let _ = tokio::time::timeout(Duration::from_secs(2), stream.quit()).await;
                sz
            }
            Err(_) => None,
        };

        Ok(MediaInfo {
            title: target.filename,
            author: target.host,
            platform: "ftp".to_string(),
            duration_seconds: None,
            thumbnail_url: None,
            available_qualities: vec![VideoQuality {
                label: "original".to_string(),
                width: 0,
                height: 0,
                url: url.to_string(),
                format: "ftp".to_string(),
            }],
            media_type: MediaType::File,
            file_size_bytes: size,
        })
    }

    async fn download(
        &self,
        info: &MediaInfo,
        opts: &DownloadOptions,
        progress: mpsc::Sender<ProgressUpdate>,
    ) -> Result<DownloadResult> {
        let _ = progress.send(ProgressUpdate::percent(0.0)).await;

        let file_url = info
            .available_qualities
            .first()
            .map(|q| q.url.as_str())
            .filter(|u| !u.is_empty())
            .ok_or_else(|| anyhow!("No URL available"))?;

        let target = parse_ftp_url(file_url)?;
        let raw_name = if info.title.is_empty() {
            target.filename.clone()
        } else {
            info.title.clone()
        };
        let filename = crate::core::conflict::sanitize_windows_reserved(&raw_name);
        let filename = if filename.is_empty() {
            target.filename.clone()
        } else {
            filename
        };

        tokio::fs::create_dir_all(&opts.output_dir).await?;
        let policy = opts.conflict_policy.unwrap_or_default();
        let output_path = match crate::core::conflict::resolve_output_path(
            opts.output_dir.join(&filename),
            policy,
        ) {
            crate::core::conflict::ConflictResolution::SkipExisting(existing) => {
                let bytes = tokio::fs::metadata(&existing)
                    .await
                    .map(|m| m.len())
                    .unwrap_or(0);
                let _ = progress.send(ProgressUpdate::percent(100.0)).await;
                return Ok(DownloadResult {
                    file_path: existing,
                    file_size_bytes: bytes,
                    duration_seconds: 0.0,
                    torrent_id: None,
                });
            }
            crate::core::conflict::ConflictResolution::UsePath(p) => p,
        };

        let mut stream = connect_ftp(&target).await?;
        let total_bytes = tokio::time::timeout(STEP_TIMEOUT, stream.size(&target.remote_path))
            .await
            .ok()
            .and_then(|r| r.ok())
            .map(|n| n as u64)
            .or(info.file_size_bytes);

        let part_path = part_path_for(&output_path);
        let mut downloaded: u64 = 0;
        let existing_len = tokio::fs::metadata(&part_path)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        let can_resume = existing_len > 0 && total_bytes.is_none_or(|t| existing_len < t);

        if can_resume
            && tokio::time::timeout(STEP_TIMEOUT, stream.resume_transfer(existing_len as usize))
                .await
                .is_ok_and(|r| r.is_ok())
        {
            downloaded = existing_len;
        }

        let mut file = if downloaded > 0 {
            tokio::fs::OpenOptions::new()
                .append(true)
                .open(&part_path)
                .await?
        } else {
            tokio::fs::File::create(&part_path).await?
        };

        let mut remote =
            tokio::time::timeout(STEP_TIMEOUT, stream.retr_as_stream(&target.remote_path))
                .await
                .map_err(|_| anyhow!("FTP RETR timed out"))?
                .map_err(|e| anyhow!("FTP RETR failed: {e}"))?;

        let started = Instant::now();
        let mut last_emit = Instant::now();
        let mut session_bytes: u64 = 0;
        let mut buf = vec![0u8; CHUNK_SIZE];

        loop {
            let read_res = tokio::select! {
                _ = opts.cancel_token.cancelled() => {
                    drop(remote);
                    let _ = tokio::time::timeout(Duration::from_secs(2), stream.quit()).await;
                    return Err(anyhow!("Download cancelled"));
                }
                r = tokio::time::timeout(IDLE_TIMEOUT, remote.read(&mut buf)) => r,
            };
            let n = read_res
                .map_err(|_| anyhow!("FTP read timed out"))?
                .map_err(|e| anyhow!("FTP read failed: {e}"))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n]).await?;
            downloaded = downloaded.saturating_add(n as u64);
            session_bytes = session_bytes.saturating_add(n as u64);
            crate::core::bandwidth_limiter::throttle(n, Some(&opts.cancel_token)).await;

            if last_emit.elapsed() >= Duration::from_millis(200) {
                last_emit = Instant::now();
                let elapsed = started.elapsed().as_secs_f64().max(0.001);
                let speed = session_bytes as f64 / elapsed;
                let pct = total_bytes
                    .filter(|&t| t > 0)
                    .map(|t| (downloaded as f64 / t as f64 * 100.0).min(99.9))
                    .unwrap_or(0.0);
                let eta = total_bytes.and_then(|t| {
                    if speed > 1.0 && t > downloaded {
                        Some(((t - downloaded) as f64 / speed) as u64)
                    } else {
                        None
                    }
                });
                let _ = progress.try_send(ProgressUpdate::rich(
                    pct,
                    Some(downloaded),
                    total_bytes,
                    Some(speed),
                    eta,
                ));
            }
        }

        file.flush().await?;
        drop(file);

        let _ = tokio::time::timeout(STEP_TIMEOUT, remote.finish()).await;
        let _ = tokio::time::timeout(Duration::from_secs(2), stream.quit()).await;

        tokio::fs::rename(&part_path, &output_path).await?;
        let _ = progress
            .send(ProgressUpdate::rich(
                100.0,
                Some(downloaded),
                total_bytes.or(Some(downloaded)),
                Some(0.0),
                Some(0),
            ))
            .await;

        Ok(DownloadResult {
            file_path: output_path,
            file_size_bytes: downloaded,
            duration_seconds: started.elapsed().as_secs_f64(),
            torrent_id: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_anonymous_ftp_url() {
        let p = parse_ftp_url("ftp://ftp.example.org/pub/releases/archive.tar.gz").unwrap();
        assert!(!p.secure);
        assert_eq!(p.host, "ftp.example.org");
        assert_eq!(p.port, 21);
        assert_eq!(p.user, "anonymous");
        assert_eq!(p.password, "anonymous@");
        assert_eq!(p.remote_path, "/pub/releases/archive.tar.gz");
        assert_eq!(p.filename, "archive.tar.gz");
    }

    #[test]
    fn parses_authenticated_ftps_url_with_custom_port() {
        let p = parse_ftp_url("ftps://alice:s%40cret@files.example.org:2121/dir/my%20file.zip")
            .unwrap();
        assert!(p.secure);
        assert_eq!(p.host, "files.example.org");
        assert_eq!(p.port, 2121);
        assert_eq!(p.user, "alice");
        assert_eq!(p.password, "s@cret");
        assert_eq!(p.remote_path, "/dir/my file.zip");
        assert_eq!(p.filename, "my file.zip");
    }

    #[test]
    fn rejects_non_ftp_or_directory_urls() {
        assert!(parse_ftp_url("https://example.org/file.zip").is_err());
        assert!(parse_ftp_url("ftp://ftp.example.org/").is_err());
        assert!(parse_ftp_url("ftp://ftp.example.org/pub/").is_err());
        assert!(!is_ftp_file_url("http://example.org/a.bin"));
        assert!(is_ftp_file_url("ftp://mirror.example.org/iso/linux.iso"));
    }
}
