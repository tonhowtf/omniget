use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::anyhow;
use futures::StreamExt;

pub const MAX_THUMB_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_CACHED_THUMBS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Jpeg,
    Png,
    Webp,
}

pub fn sniff_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some(ImageFormat::Jpeg);
    }
    if bytes.len() >= 8 && bytes[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some(ImageFormat::Png);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(ImageFormat::Webp);
    }
    None
}

pub fn cache_key(url: &str) -> String {
    let hex = blake3::hash(url.as_bytes()).to_hex();
    hex[..16].to_string()
}

pub fn cache_dir() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::core::paths::app_data_dir().map(|d| d.join("thumbnails"))
}

pub fn cached_path_in(dir: &Path, url: &str) -> PathBuf {
    dir.join(format!("{}.jpg", cache_key(url)))
}

pub fn evict_oldest(dir: &Path, max_files: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, SystemTime)> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.extension().and_then(|s| s.to_str()) != Some("jpg") {
                return None;
            }
            let modified = e
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            Some((path, modified))
        })
        .collect();
    if files.len() <= max_files {
        return;
    }
    files.sort_by_key(|(_, m)| *m);
    let to_remove = files.len() - max_files;
    for (path, _) in files.into_iter().take(to_remove) {
        let _ = std::fs::remove_file(path);
    }
}

async fn fetch_bounded_bytes(client: &reqwest::Client, url: &str) -> anyhow::Result<Vec<u8>> {
    let resp = tokio::time::timeout(Duration::from_secs(15), client.get(url).send())
        .await
        .map_err(|_| anyhow!("Thumbnail download timed out"))?
        .map_err(|e| anyhow!("Failed to download thumbnail: {}", e))?;

    if !resp.status().is_success() {
        return Err(anyhow!("HTTP {} downloading thumbnail", resp.status()));
    }
    if let Some(len) = resp.content_length() {
        if len as usize > MAX_THUMB_BYTES {
            return Err(anyhow!("Thumbnail exceeds {} byte limit", MAX_THUMB_BYTES));
        }
    }

    let mut out = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(15), stream.next())
        .await
        .map_err(|_| anyhow!("Thumbnail read timed out"))?
    {
        let chunk = chunk.map_err(|e| anyhow!("Failed to read thumbnail: {}", e))?;
        if out.len().saturating_add(chunk.len()) > MAX_THUMB_BYTES {
            return Err(anyhow!("Thumbnail exceeds {} byte limit", MAX_THUMB_BYTES));
        }
        out.extend_from_slice(&chunk);
    }
    if out.is_empty() {
        return Err(anyhow!("Thumbnail response was empty"));
    }
    Ok(out)
}

pub async fn get_or_fetch_in(
    dir: &Path,
    client: &reqwest::Client,
    url: &str,
) -> anyhow::Result<PathBuf> {
    let dest = cached_path_in(dir, url);
    if dest.is_file() {
        return Ok(dest);
    }
    std::fs::create_dir_all(dir)?;

    let bytes = fetch_bounded_bytes(client, url).await?;
    let format = sniff_image_format(&bytes)
        .ok_or_else(|| anyhow!("Unsupported or invalid thumbnail image format"))?;

    let tmp_jpg = dir.join(format!(".tmp_{}.jpg", uuid::Uuid::new_v4()));
    match format {
        ImageFormat::Jpeg => {
            std::fs::write(&tmp_jpg, &bytes)?;
        }
        ImageFormat::Png | ImageFormat::Webp => {
            let ext = if format == ImageFormat::Png {
                "png"
            } else {
                "webp"
            };
            let raw_tmp = dir.join(format!(".tmp_{}.{}", uuid::Uuid::new_v4(), ext));
            std::fs::write(&raw_tmp, &bytes)?;
            let status = crate::core::process::command("ffmpeg")
                .kill_on_drop(true)
                .args([
                    "-y",
                    "-v",
                    "error",
                    "-i",
                    &raw_tmp.to_string_lossy(),
                    "-frames:v",
                    "1",
                    "-q:v",
                    "3",
                    &tmp_jpg.to_string_lossy(),
                ])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .await;
            let _ = std::fs::remove_file(&raw_tmp);
            match status {
                Ok(st) if st.success() && tmp_jpg.is_file() => {}
                _ => {
                    let _ = std::fs::remove_file(&tmp_jpg);
                    return Err(anyhow!("Failed to convert thumbnail to JPEG"));
                }
            }
        }
    }

    if std::fs::rename(&tmp_jpg, &dest).is_err() {
        let _ = std::fs::remove_file(&tmp_jpg);
        if dest.is_file() {
            return Ok(dest);
        }
        return Err(anyhow!("Failed to store cached thumbnail"));
    }

    evict_oldest(dir, MAX_CACHED_THUMBS);
    Ok(dest)
}

pub async fn get_or_fetch(client: &reqwest::Client, url: &str) -> anyhow::Result<PathBuf> {
    let dir = cache_dir().ok_or_else(|| anyhow!("Thumbnail cache directory unavailable"))?;
    get_or_fetch_in(&dir, client, url).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_jpeg_png_and_webp_magic_bytes() {
        assert_eq!(
            sniff_image_format(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(
            sniff_image_format(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00]),
            Some(ImageFormat::Png)
        );
        assert_eq!(
            sniff_image_format(b"RIFF\x10\x00\x00\x00WEBP"),
            Some(ImageFormat::Webp)
        );
        assert_eq!(sniff_image_format(b"<html>nope</html>"), None);
    }

    #[test]
    fn evict_oldest_enforces_cap() {
        let tmp = tempfile::tempdir().unwrap();
        for i in 0..5 {
            let p = tmp.path().join(format!("t{i}.jpg"));
            std::fs::write(&p, [0xFF, 0xD8, 0xFF, i as u8]).unwrap();
            std::thread::sleep(Duration::from_millis(15));
        }
        evict_oldest(tmp.path(), 3);
        let remaining: usize = std::fs::read_dir(tmp.path()).unwrap().count();
        assert_eq!(remaining, 3);
    }
}
