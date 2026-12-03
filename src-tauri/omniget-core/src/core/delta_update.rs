use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const MAGIC: &[u8; 8] = b"OMNIDLT1";
const ZSTD_LEVEL: i32 = 15;
const MAX_DELTA_FILE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeltaPatchMeta {
    pub algorithm: String,
    pub from_sha256: String,
    pub to_sha256: String,
    pub from_size: u64,
    pub to_size: u64,
    pub patch_size: u64,
    pub patch_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeltaEntry {
    pub from_version: String,
    pub from_sha256: String,
    pub to_sha256: String,
    pub patch_sha256: String,
    pub patch_size: u64,
    pub url: String,
    pub signature: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DeltaManifest {
    pub version: String,
    #[serde(default)]
    pub platforms: HashMap<String, Vec<DeltaEntry>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeltaApplyResult {
    pub bytes_written: u64,
    pub sha256: String,
}

pub fn sha256_file(path: &Path) -> Result<(String, u64)> {
    let mut file = BufReader::new(
        File::open(path).with_context(|| format!("failed to open {}", path.display()))?,
    );
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    Ok((hex::encode(hasher.finalize()), total))
}

fn read_bounded(path: &Path) -> Result<Vec<u8>> {
    let meta =
        std::fs::metadata(path).with_context(|| format!("failed to stat {}", path.display()))?;
    if meta.len() > MAX_DELTA_FILE_BYTES {
        bail!(
            "file {} exceeds delta limit ({} > {} bytes)",
            path.display(),
            meta.len(),
            MAX_DELTA_FILE_BYTES
        );
    }
    std::fs::read(path).with_context(|| format!("failed to read {}", path.display()))
}

pub fn create_delta_patch(
    old_path: &Path,
    new_path: &Path,
    patch_path: &Path,
) -> Result<DeltaPatchMeta> {
    let old_bytes = read_bounded(old_path)?;
    let new_bytes = read_bounded(new_path)?;
    let from_sha256 = hex::encode(Sha256::digest(&old_bytes));
    let to_sha256 = hex::encode(Sha256::digest(&new_bytes));
    let from_size = old_bytes.len() as u64;
    let to_size = new_bytes.len() as u64;

    if let Some(parent) = patch_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let tmp_path = patch_path.with_extension("omnidelta.new");
    {
        let out = File::create(&tmp_path)
            .with_context(|| format!("failed to create {}", tmp_path.display()))?;
        let mut writer = BufWriter::new(out);

        let header = serde_json::json!({
            "algorithm": "zstd-dict-v1",
            "from_sha256": from_sha256,
            "to_sha256": to_sha256,
            "from_size": from_size,
            "to_size": to_size,
        });
        let header_bytes = serde_json::to_vec(&header)?;
        let header_len = u32::try_from(header_bytes.len())
            .map_err(|_| anyhow!("delta header exceeds u32::MAX"))?;

        writer.write_all(MAGIC)?;
        writer.write_all(&header_len.to_le_bytes())?;
        writer.write_all(&header_bytes)?;

        let mut encoder =
            zstd::stream::write::Encoder::with_dictionary(&mut writer, ZSTD_LEVEL, &old_bytes)
                .context("failed to initialize zstd dictionary encoder")?;
        encoder.include_checksum(true)?;
        encoder.write_all(&new_bytes)?;
        encoder.finish()?;
        writer.flush()?;
    }

    std::fs::rename(&tmp_path, patch_path)?;
    let (patch_sha256, patch_size) = sha256_file(patch_path)?;

    Ok(DeltaPatchMeta {
        algorithm: "zstd-dict-v1".to_string(),
        from_sha256,
        to_sha256,
        from_size,
        to_size,
        patch_size,
        patch_sha256,
    })
}

#[derive(Deserialize)]
struct PatchHeader {
    algorithm: String,
    from_sha256: String,
    to_sha256: String,
    from_size: u64,
    to_size: u64,
}

pub fn apply_delta_patch(
    old_path: &Path,
    patch_path: &Path,
    output_path: &Path,
) -> Result<DeltaApplyResult> {
    let mut patch_reader = BufReader::new(
        File::open(patch_path)
            .with_context(|| format!("failed to open patch {}", patch_path.display()))?,
    );

    let mut magic = [0u8; 8];
    patch_reader
        .read_exact(&mut magic)
        .context("patch file is truncated (magic)")?;
    if &magic != MAGIC {
        bail!("invalid delta patch magic");
    }

    let mut len_buf = [0u8; 4];
    patch_reader
        .read_exact(&mut len_buf)
        .context("patch file is truncated (header length)")?;
    let header_len = u32::from_le_bytes(len_buf) as usize;
    if header_len == 0 || header_len > 64 * 1024 {
        bail!("invalid delta header length: {header_len}");
    }

    let mut header_bytes = vec![0u8; header_len];
    patch_reader
        .read_exact(&mut header_bytes)
        .context("patch file is truncated (header)")?;
    let header: PatchHeader =
        serde_json::from_slice(&header_bytes).context("invalid delta header JSON")?;
    if header.algorithm != "zstd-dict-v1" {
        bail!("unsupported delta algorithm: {}", header.algorithm);
    }

    let old_bytes = read_bounded(old_path)?;
    if old_bytes.len() as u64 != header.from_size {
        bail!(
            "source file size mismatch: expected {} bytes, got {}",
            header.from_size,
            old_bytes.len()
        );
    }
    let actual_from = hex::encode(Sha256::digest(&old_bytes));
    if actual_from != header.from_sha256 {
        bail!("source file SHA-256 mismatch; full update required");
    }

    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp_path = output_path.with_extension("patched.new");

    let mut decoder = zstd::stream::read::Decoder::with_dictionary(patch_reader, &old_bytes)
        .context("failed to initialize zstd dictionary decoder")?;
    let mut hasher = Sha256::new();
    let mut written = 0u64;
    {
        let out = File::create(&tmp_path)
            .with_context(|| format!("failed to create {}", tmp_path.display()))?;
        let mut writer = BufWriter::new(out);
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = decoder.read(&mut buf)?;
            if n == 0 {
                break;
            }
            written = written.saturating_add(n as u64);
            if written > header.to_size {
                drop(writer);
                let _ = std::fs::remove_file(&tmp_path);
                bail!(
                    "patched output exceeded expected size ({} bytes)",
                    header.to_size
                );
            }
            hasher.update(&buf[..n]);
            writer.write_all(&buf[..n])?;
        }
        writer.flush()?;
    }

    let actual_to = hex::encode(hasher.finalize());
    if written != header.to_size || actual_to != header.to_sha256 {
        let _ = std::fs::remove_file(&tmp_path);
        bail!(
            "patched output verification failed (size {written}/{} or SHA-256 mismatch)",
            header.to_size
        );
    }

    std::fs::rename(&tmp_path, output_path)?;
    Ok(DeltaApplyResult {
        bytes_written: written,
        sha256: actual_to,
    })
}

pub fn select_delta_entry<'a>(
    manifest: &'a DeltaManifest,
    current_version: &str,
    current_sha256: &str,
    platform: &str,
) -> Option<&'a DeltaEntry> {
    let entries = manifest.platforms.get(platform)?;
    entries.iter().find(|e| {
        e.from_version == current_version && e.from_sha256.eq_ignore_ascii_case(current_sha256)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_delta_patch_is_small_and_exact() {
        let dir = tempfile::tempdir().unwrap();
        let old_path = dir.path().join("old.bin");
        let new_path = dir.path().join("new.bin");
        let patch_path = dir.path().join("update.omnidelta");
        let out_path = dir.path().join("reconstructed.bin");

        let mut old_data = vec![0u8; 256 * 1024];
        for (i, b) in old_data.iter_mut().enumerate() {
            *b = ((i.wrapping_mul(31) ^ (i >> 5)) & 0xff) as u8;
        }
        let mut new_data = old_data.clone();
        for b in &mut new_data[12_000..16_000] {
            *b = b.wrapping_add(7);
        }
        new_data.extend_from_slice(b"omniget-v1.0.3-trailer");

        std::fs::write(&old_path, &old_data).unwrap();
        std::fs::write(&new_path, &new_data).unwrap();

        let meta = create_delta_patch(&old_path, &new_path, &patch_path).unwrap();
        assert_eq!(meta.algorithm, "zstd-dict-v1");
        assert!(
            meta.patch_size < (meta.to_size / 5),
            "expected compact delta patch, got {} vs {} bytes",
            meta.patch_size,
            meta.to_size
        );

        let applied = apply_delta_patch(&old_path, &patch_path, &out_path).unwrap();
        assert_eq!(applied.sha256, meta.to_sha256);
        assert_eq!(applied.bytes_written, new_data.len() as u64);
        assert_eq!(std::fs::read(&out_path).unwrap(), new_data);
    }

    #[test]
    fn rejects_mismatched_source_file() {
        let dir = tempfile::tempdir().unwrap();
        let old_path = dir.path().join("old.bin");
        let wrong_path = dir.path().join("wrong.bin");
        let new_path = dir.path().join("new.bin");
        let patch_path = dir.path().join("update.omnidelta");
        let out_path = dir.path().join("out.bin");

        std::fs::write(&old_path, b"version-1-payload-abcdef").unwrap();
        std::fs::write(&wrong_path, b"version-X-payload-abcdef").unwrap();
        std::fs::write(&new_path, b"version-2-payload-abcdef").unwrap();

        create_delta_patch(&old_path, &new_path, &patch_path).unwrap();
        let err = apply_delta_patch(&wrong_path, &patch_path, &out_path).unwrap_err();
        assert!(err.to_string().contains("SHA-256 mismatch"));
        assert!(!out_path.exists());
    }
}
