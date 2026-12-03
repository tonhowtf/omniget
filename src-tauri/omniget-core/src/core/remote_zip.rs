use std::collections::{BTreeSet, HashSet};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio_util::sync::CancellationToken;

use crate::core::conflict::sanitize_windows_reserved;
use crate::core::http_fetcher::probe_remote;

const TAIL_SIZE: u64 = (64 << 10) + 98;
const MAX_CENTRAL_SIZE: u64 = 4 << 20;
const MAX_ENTRIES: usize = 10_000;
const COALESCE_GAP_BYTES: u64 = 64 * 1024;
const RANGE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Error)]
pub enum RemoteZipError {
    #[error("remote server does not support HTTP Range requests")]
    RangeNotSupported,
    #[error("remote archive size is unknown")]
    UnknownSize,
    #[error("not a valid ZIP archive: {0}")]
    InvalidZip(String),
    #[error("central directory exceeds maximum supported size ({0} bytes)")]
    CentralDirectoryTooLarge(u64),
    #[error("archive contains unsafe path: {0}")]
    UnsafePath(String),
    #[error("archive contains encrypted entry: {0}")]
    EncryptedEntry(String),
    #[error("HTTP range fetch failed: {0}")]
    Http(String),
    #[error("no entries selected")]
    NoSelection,
    #[error("operation cancelled")]
    Cancelled,
    #[error("io error: {0}")]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteZipEntry {
    pub index: usize,
    pub path: String,
    pub raw_name: String,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub local_header_offset: u64,
    pub window_end: u64,
    pub is_dir: bool,
    pub encrypted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteZipManifest {
    pub url: String,
    pub filename: String,
    pub total_bytes: u64,
    pub central_offset: u64,
    pub tail_offset: u64,
    pub entries: Vec<RemoteZipEntry>,
    #[serde(skip)]
    pub tail_bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteSpan {
    pub start: u64,
    pub end: u64,
}

impl ByteSpan {
    pub fn len(self) -> u64 {
        self.end.saturating_sub(self.start)
    }

    pub fn is_empty(self) -> bool {
        self.end <= self.start
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteZipExtractResult {
    pub output_dir: PathBuf,
    pub extracted_files: Vec<PathBuf>,
    pub total_bytes_fetched: u64,
    pub archive_total_bytes: u64,
}

pub struct SparseSlice {
    total_size: u64,
    cursor: u64,
    segments: Vec<(u64, Vec<u8>)>,
}

impl SparseSlice {
    pub fn new(total_size: u64) -> Self {
        Self {
            total_size,
            cursor: 0,
            segments: Vec::new(),
        }
    }

    pub fn add_segment(&mut self, offset: u64, data: Vec<u8>) {
        if !data.is_empty() {
            self.segments.push((offset, data));
            self.segments.sort_by_key(|(o, _)| *o);
        }
    }
}

impl Read for SparseSlice {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.cursor >= self.total_size || buf.is_empty() {
            return Ok(0);
        }
        let mut total_read = 0usize;
        while total_read < buf.len() && self.cursor < self.total_size {
            let mut found = false;
            for (seg_start, data) in &self.segments {
                let seg_end = seg_start.saturating_add(data.len() as u64);
                if self.cursor >= *seg_start && self.cursor < seg_end {
                    let local_off = (self.cursor - *seg_start) as usize;
                    let avail = data.len() - local_off;
                    let take = avail.min(buf.len() - total_read);
                    buf[total_read..total_read + take]
                        .copy_from_slice(&data[local_off..local_off + take]);
                    self.cursor += take as u64;
                    total_read += take;
                    found = true;
                    break;
                }
            }
            if !found {
                if total_read > 0 {
                    break;
                }
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!("unmapped sparse read at offset {}", self.cursor),
                ));
            }
        }
        Ok(total_read)
    }
}

impl Seek for SparseSlice {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let next: i128 = match pos {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::Current(d) => self.cursor as i128 + d as i128,
            SeekFrom::End(d) => self.total_size as i128 + d as i128,
        };
        if next < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek before start of stream",
            ));
        }
        self.cursor = (next as u64).min(self.total_size);
        Ok(self.cursor)
    }
}

pub fn parse_central_offset(tail: &[u8], tail_offset: u64) -> Result<u64, RemoteZipError> {
    let eocd_pos = tail
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .ok_or_else(|| RemoteZipError::InvalidZip("missing EOCD record".into()))?;
    if eocd_pos + 22 > tail.len() {
        return Err(RemoteZipError::InvalidZip("truncated EOCD record".into()));
    }
    let mut central_size =
        u32::from_le_bytes(tail[eocd_pos + 12..eocd_pos + 16].try_into().unwrap()) as u64;
    let mut end_pos = eocd_pos;

    if eocd_pos >= 20 && &tail[eocd_pos - 20..eocd_pos - 16] == b"PK\x06\x07" {
        let locator = eocd_pos - 20;
        if locator < 56 || &tail[locator - 56..locator - 52] != b"PK\x06\x06" {
            return Err(RemoteZipError::InvalidZip(
                "missing ZIP64 EOCD record".into(),
            ));
        }
        end_pos = locator - 56;
        central_size = u64::from_le_bytes(tail[end_pos + 40..end_pos + 48].try_into().unwrap());
    }

    let abs_end = tail_offset
        .checked_add(end_pos as u64)
        .ok_or_else(|| RemoteZipError::InvalidZip("offset overflow".into()))?;
    abs_end
        .checked_sub(central_size)
        .ok_or_else(|| RemoteZipError::InvalidZip("invalid central directory size".into()))
}

pub fn sanitize_entry_path(raw: &str) -> Result<String, RemoteZipError> {
    if raw.contains('\0') || raw.starts_with('/') || raw.starts_with('\\') {
        return Err(RemoteZipError::UnsafePath(raw.to_string()));
    }
    let normalized = raw.replace('\\', "/");
    let mut parts = Vec::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains(':') {
            return Err(RemoteZipError::UnsafePath(raw.to_string()));
        }
        let safe = sanitize_windows_reserved(part);
        if safe.is_empty() || safe == "." || safe == ".." {
            return Err(RemoteZipError::UnsafePath(raw.to_string()));
        }
        parts.push(safe);
    }
    if parts.is_empty() {
        return Err(RemoteZipError::UnsafePath(raw.to_string()));
    }
    Ok(parts.join("/"))
}

pub fn coalesce_spans(entries: &[RemoteZipEntry], selected: &[usize]) -> Vec<ByteSpan> {
    let mut spans: Vec<ByteSpan> = selected
        .iter()
        .filter_map(|&idx| entries.iter().find(|e| e.index == idx && !e.is_dir))
        .filter(|e| e.window_end > e.local_header_offset)
        .map(|e| ByteSpan {
            start: e.local_header_offset,
            end: e.window_end,
        })
        .collect();
    spans.sort_by_key(|s| (s.start, s.end));

    let mut merged: Vec<ByteSpan> = Vec::new();
    for span in spans {
        if let Some(last) = merged.last_mut() {
            if span.start <= last.end.saturating_add(COALESCE_GAP_BYTES) {
                last.end = last.end.max(span.end);
                continue;
            }
        }
        merged.push(span);
    }
    merged
}

pub async fn fetch_range_exact(
    client: &reqwest::Client,
    url: &str,
    headers: Option<&reqwest::header::HeaderMap>,
    offset: u64,
    length: u64,
) -> Result<Vec<u8>, RemoteZipError> {
    if length == 0 {
        return Ok(Vec::new());
    }
    let end = offset
        .checked_add(length - 1)
        .ok_or_else(|| RemoteZipError::Http("range overflow".into()))?;
    let mut req = client.get(url);
    if let Some(h) = headers {
        let mut clean = h.clone();
        clean.remove(reqwest::header::RANGE);
        req = req.headers(clean);
    }
    req = req
        .header(reqwest::header::RANGE, format!("bytes={}-{}", offset, end))
        .header(reqwest::header::ACCEPT_ENCODING, "identity");

    let resp = tokio::time::timeout(RANGE_TIMEOUT, req.send())
        .await
        .map_err(|_| RemoteZipError::Http("range request timed out".into()))?
        .map_err(|e| RemoteZipError::Http(e.to_string()))?;

    if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(RemoteZipError::RangeNotSupported);
    }
    let bytes = tokio::time::timeout(RANGE_TIMEOUT, resp.bytes())
        .await
        .map_err(|_| RemoteZipError::Http("range body timed out".into()))?
        .map_err(|e| RemoteZipError::Http(e.to_string()))?;
    if bytes.len() as u64 != length {
        return Err(RemoteZipError::Http(format!(
            "incomplete range response: expected {} bytes, got {}",
            length,
            bytes.len()
        )));
    }
    Ok(bytes.to_vec())
}

pub async fn inspect_remote_zip(
    client: &reqwest::Client,
    url: &str,
    headers: Option<&reqwest::header::HeaderMap>,
) -> Result<RemoteZipManifest, RemoteZipError> {
    let probe = probe_remote(client, url, headers, Duration::from_secs(15))
        .await
        .map_err(|e| RemoteZipError::Http(e.to_string()))?;
    if !probe.accept_ranges {
        return Err(RemoteZipError::RangeNotSupported);
    }
    let total_bytes = probe.content_length.ok_or(RemoteZipError::UnknownSize)?;
    if total_bytes < 22 {
        return Err(RemoteZipError::InvalidZip("file too small".into()));
    }

    let mut tail_offset = total_bytes.saturating_sub(TAIL_SIZE);
    let mut tail_bytes =
        fetch_range_exact(client, url, headers, tail_offset, total_bytes - tail_offset).await?;
    let central_offset = parse_central_offset(&tail_bytes, tail_offset)?;
    let central_span = total_bytes.saturating_sub(central_offset);
    if central_span > MAX_CENTRAL_SIZE {
        return Err(RemoteZipError::CentralDirectoryTooLarge(central_span));
    }

    if central_offset < tail_offset {
        let mut prefix = fetch_range_exact(
            client,
            url,
            headers,
            central_offset,
            tail_offset - central_offset,
        )
        .await?;
        prefix.extend_from_slice(&tail_bytes);
        tail_bytes = prefix;
        tail_offset = central_offset;
    }

    let filename = probe.filename.unwrap_or_else(|| filename_fallback(url));

    let entries = parse_entries_from_tail(total_bytes, central_offset, tail_offset, &tail_bytes)?;

    Ok(RemoteZipManifest {
        url: url.to_string(),
        filename,
        total_bytes,
        central_offset,
        tail_offset,
        entries,
        tail_bytes,
    })
}

fn parse_entries_from_tail(
    total_bytes: u64,
    central_offset: u64,
    tail_offset: u64,
    tail_bytes: &[u8],
) -> Result<Vec<RemoteZipEntry>, RemoteZipError> {
    let mut slice = SparseSlice::new(total_bytes);
    slice.add_segment(tail_offset, tail_bytes.to_vec());
    let mut archive =
        zip::ZipArchive::new(slice).map_err(|e| RemoteZipError::InvalidZip(e.to_string()))?;

    let count = archive.len();
    if count > MAX_ENTRIES {
        return Err(RemoteZipError::InvalidZip(format!(
            "too many archive entries ({})",
            count
        )));
    }

    struct RawMeta {
        raw_name: String,
        safe_path: String,
        compressed_size: u64,
        uncompressed_size: u64,
        local_header_offset: u64,
        encrypted: bool,
    }

    let mut metas = Vec::new();
    let mut seen_paths = HashSet::new();
    let mut starts = BTreeSet::new();
    starts.insert(central_offset);

    for i in 0..count {
        let file = archive
            .by_index_raw(i)
            .map_err(|e| RemoteZipError::InvalidZip(e.to_string()))?;
        if file.is_dir() {
            continue;
        }
        let raw_name = file
            .name()
            .map_err(|e| RemoteZipError::InvalidZip(e.to_string()))?
            .into_owned();
        let safe_path = sanitize_entry_path(&raw_name)?;
        if !seen_paths.insert(safe_path.to_ascii_lowercase()) {
            return Err(RemoteZipError::UnsafePath(format!(
                "duplicate path: {}",
                safe_path
            )));
        }
        let offset = file.header_start();
        starts.insert(offset);
        metas.push(RawMeta {
            raw_name,
            safe_path,
            compressed_size: file.compressed_size(),
            uncompressed_size: file.size(),
            local_header_offset: offset,
            encrypted: file.encrypted(),
        });
    }

    metas.sort_by_key(|m| m.local_header_offset);
    let starts_vec: Vec<u64> = starts.into_iter().collect();

    let mut entries = Vec::with_capacity(metas.len());
    for (idx, meta) in metas.into_iter().enumerate() {
        let next_pos = starts_vec.partition_point(|&s| s <= meta.local_header_offset);
        let window_end = starts_vec.get(next_pos).copied().unwrap_or(central_offset);
        entries.push(RemoteZipEntry {
            index: idx,
            path: meta.safe_path,
            raw_name: meta.raw_name,
            compressed_size: meta.compressed_size,
            uncompressed_size: meta.uncompressed_size,
            local_header_offset: meta.local_header_offset,
            window_end,
            is_dir: false,
            encrypted: meta.encrypted,
        });
    }

    if entries.is_empty() {
        return Err(RemoteZipError::InvalidZip(
            "archive contains no files".into(),
        ));
    }
    Ok(entries)
}

pub async fn extract_remote_zip_entries<F>(
    client: &reqwest::Client,
    manifest: &RemoteZipManifest,
    selected_indices: &[usize],
    output_dir: &Path,
    headers: Option<&reqwest::header::HeaderMap>,
    cancel: Option<&CancellationToken>,
    mut on_progress: F,
) -> Result<RemoteZipExtractResult, RemoteZipError>
where
    F: FnMut(u64, u64),
{
    if selected_indices.is_empty() {
        return Err(RemoteZipError::NoSelection);
    }

    let mut chosen: Vec<&RemoteZipEntry> = Vec::new();
    for &idx in selected_indices {
        if let Some(entry) = manifest
            .entries
            .iter()
            .find(|e| e.index == idx && !e.is_dir)
        {
            if entry.encrypted {
                return Err(RemoteZipError::EncryptedEntry(entry.path.clone()));
            }
            chosen.push(entry);
        }
    }
    if chosen.is_empty() {
        return Err(RemoteZipError::NoSelection);
    }

    let spans = coalesce_spans(&manifest.entries, selected_indices);
    let total_fetch: u64 = spans.iter().map(|s| s.len()).sum();

    let mut sparse = SparseSlice::new(manifest.total_bytes);
    sparse.add_segment(manifest.tail_offset, manifest.tail_bytes.clone());

    let mut fetched: u64 = 0;
    for span in &spans {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(RemoteZipError::Cancelled);
        }
        let data =
            fetch_range_exact(client, &manifest.url, headers, span.start, span.len()).await?;
        fetched += data.len() as u64;
        sparse.add_segment(span.start, data);
        on_progress(fetched, total_fetch);
    }

    let target_dir = output_dir.to_path_buf();
    let specs: Vec<(String, String)> = chosen
        .iter()
        .map(|e| (e.raw_name.clone(), e.path.clone()))
        .collect();

    let extracted_files =
        crate::core::blocking::spawn_blocking(move || -> Result<Vec<PathBuf>, RemoteZipError> {
            std::fs::create_dir_all(&target_dir)?;
            let canonical_root = target_dir
                .canonicalize()
                .unwrap_or_else(|_| target_dir.clone());
            let mut archive = zip::ZipArchive::new(sparse)
                .map_err(|e| RemoteZipError::InvalidZip(e.to_string()))?;
            let mut out_files = Vec::with_capacity(specs.len());

            for (raw_name, safe_rel) in specs {
                let mut entry = archive
                    .by_name(&raw_name)
                    .map_err(|e| RemoteZipError::InvalidZip(e.to_string()))?;
                let dest = target_dir.join(&safe_rel);
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent)?;
                    let canon_parent = parent
                        .canonicalize()
                        .unwrap_or_else(|_| parent.to_path_buf());
                    if !canon_parent.starts_with(&canonical_root) {
                        return Err(RemoteZipError::UnsafePath(safe_rel));
                    }
                }
                let tmp = dest.with_extension("omniget.tmp");
                {
                    let mut out_file = std::fs::File::create(&tmp)?;
                    io::copy(&mut entry, &mut out_file)?;
                }
                std::fs::rename(&tmp, &dest)?;
                if let Some(dt) = entry.last_modified() {
                    if let Some(ts) = zip_datetime_to_unix(dt) {
                        let ft = filetime::FileTime::from_unix_time(ts, 0);
                        let _ = filetime::set_file_mtime(&dest, ft);
                    }
                }
                out_files.push(dest);
            }
            Ok(out_files)
        })
        .await
        .map_err(|e| RemoteZipError::Io(io::Error::other(e.to_string())))??;

    Ok(RemoteZipExtractResult {
        output_dir: output_dir.to_path_buf(),
        extracted_files,
        total_bytes_fetched: fetched,
        archive_total_bytes: manifest.total_bytes,
    })
}

fn zip_datetime_to_unix(dt: zip::DateTime) -> Option<i64> {
    let date =
        chrono::NaiveDate::from_ymd_opt(dt.year() as i32, dt.month() as u32, dt.day() as u32)?;
    let naive = date.and_hms_opt(dt.hour() as u32, dt.minute() as u32, dt.second() as u32)?;
    Some(naive.and_utc().timestamp())
}

fn filename_fallback(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.path().rsplit('/').next().map(|s| s.to_string()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "archive.zip".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn build_test_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buf);
            let opts =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            for (name, data) in files {
                writer.start_file(*name, opts).unwrap();
                writer.write_all(data).unwrap();
            }
            writer.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn sanitize_entry_path_blocks_traversal_and_absolute_paths() {
        assert_eq!(
            sanitize_entry_path("docs/readme.md").unwrap(),
            "docs/readme.md"
        );
        assert!(sanitize_entry_path("../secret.txt").is_err());
        assert!(sanitize_entry_path("a/../../etc/passwd").is_err());
        assert!(sanitize_entry_path("/etc/passwd").is_err());
        assert!(sanitize_entry_path("C:/Windows/win.ini").is_err());
        assert!(sanitize_entry_path("bad\0name.txt").is_err());
    }

    #[tokio::test]
    async fn inspects_and_selectively_extracts_one_file_from_remote_zip() {
        let big_junk = vec![0x5Au8; 512 * 1024];
        let wanted_content = b"omniget remote zip selective extraction works!".to_vec();
        let archive_bytes = build_test_zip(&[
            ("big/blob1.bin", &big_junk),
            ("docs/target.txt", &wanted_content),
            ("big/blob2.bin", &big_junk),
        ]);

        let body = archive_bytes.clone();
        let (base, _log) = crate::core::http_fetcher::test_server::spawn(move |_, req| {
            crate::core::http_fetcher::test_server::serve_bytes(&body, req)
        })
        .await;

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let url = format!("{base}/bundle.zip");

        let manifest = inspect_remote_zip(&client, &url, None).await.unwrap();
        assert_eq!(manifest.entries.len(), 3);
        let target = manifest
            .entries
            .iter()
            .find(|e| e.path == "docs/target.txt")
            .unwrap();

        let out_dir = tempfile::tempdir().unwrap();
        let res = extract_remote_zip_entries(
            &client,
            &manifest,
            &[target.index],
            out_dir.path(),
            None,
            None,
            |_, _| {},
        )
        .await
        .unwrap();

        assert_eq!(res.extracted_files.len(), 1);
        assert_eq!(
            std::fs::read(out_dir.path().join("docs/target.txt")).unwrap(),
            wanted_content
        );
        assert!(
            res.total_bytes_fetched < manifest.total_bytes,
            "selective fetch {} must be smaller than full archive {}",
            res.total_bytes_fetched,
            manifest.total_bytes
        );
    }
}
