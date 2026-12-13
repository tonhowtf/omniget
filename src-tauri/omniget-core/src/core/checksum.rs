use std::io::Read;
use std::path::Path;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use sha2::Digest;
use thiserror::Error;
use tokio_util::sync::CancellationToken;

const CHUNK_SIZE: usize = 4 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum ChecksumError {
    #[error("unsupported checksum algorithm: {0}")]
    UnsupportedAlgorithm(String),
    #[error("invalid expected checksum format")]
    InvalidExpectedHash,
    #[error("checksum calculation cancelled")]
    Cancelled,
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChecksumAlgorithm {
    Md5,
    Sha1,
    Sha256,
    Sha512,
    Blake3,
}

impl ChecksumAlgorithm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Md5 => "md5",
            Self::Sha1 => "sha1",
            Self::Sha256 => "sha256",
            Self::Sha512 => "sha512",
            Self::Blake3 => "blake3",
        }
    }

    pub fn expected_hex_len(self) -> usize {
        match self {
            Self::Md5 => 32,
            Self::Sha1 => 40,
            Self::Sha256 => 64,
            Self::Sha512 => 128,
            Self::Blake3 => 64,
        }
    }

    pub fn infer_from_hex(hex: &str) -> Option<Self> {
        match hex.len() {
            32 => Some(Self::Md5),
            40 => Some(Self::Sha1),
            64 => Some(Self::Sha256),
            128 => Some(Self::Sha512),
            _ => None,
        }
    }
}

impl FromStr for ChecksumAlgorithm {
    type Err = ChecksumError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().replace('-', "").as_str() {
            "md5" => Ok(Self::Md5),
            "sha1" => Ok(Self::Sha1),
            "sha256" => Ok(Self::Sha256),
            "sha512" => Ok(Self::Sha512),
            "blake3" | "b3" => Ok(Self::Blake3),
            _ => Err(ChecksumError::UnsupportedAlgorithm(s.to_string())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedExpectedChecksum {
    pub algorithm: Option<ChecksumAlgorithm>,
    pub hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChecksumResult {
    pub algorithm: ChecksumAlgorithm,
    pub hash: String,
    pub file_size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched: Option<bool>,
}

pub fn parse_expected_checksum(raw: &str) -> Result<ParsedExpectedChecksum, ChecksumError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ChecksumError::InvalidExpectedHash);
    }

    let mut algorithm: Option<ChecksumAlgorithm> = None;
    let mut candidate = trimmed;

    if let Some((prefix, rest)) = trimmed.split_once(':') {
        if let Ok(alg) = prefix.parse::<ChecksumAlgorithm>() {
            algorithm = Some(alg);
            candidate = rest.trim();
        }
    } else if let Some((lhs, rhs)) = trimmed.split_once('=') {
        let prefix = lhs
            .split(|c: char| c.is_whitespace() || c == '(')
            .next()
            .unwrap_or("");
        if let Ok(alg) = prefix.parse::<ChecksumAlgorithm>() {
            algorithm = Some(alg);
            candidate = rhs.trim();
        }
    }

    let token = candidate
        .split_whitespace()
        .next()
        .ok_or(ChecksumError::InvalidExpectedHash)?;
    let hex = token.to_ascii_lowercase();
    if hex.len() < 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ChecksumError::InvalidExpectedHash);
    }

    if let Some(alg) = algorithm {
        if hex.len() != alg.expected_hex_len() {
            return Err(ChecksumError::InvalidExpectedHash);
        }
    } else {
        algorithm = ChecksumAlgorithm::infer_from_hex(&hex);
    }

    Ok(ParsedExpectedChecksum { algorithm, hex })
}

pub fn sha256_reader(mut reader: impl Read) -> std::io::Result<(String, u64)> {
    let mut hasher = sha2::Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    Ok((hex::encode(hasher.finalize()), total))
}

pub fn compute_file_checksum_sync<F>(
    path: &Path,
    algorithm: ChecksumAlgorithm,
    cancel: Option<&CancellationToken>,
    mut on_progress: F,
) -> Result<ChecksumResult, ChecksumError>
where
    F: FnMut(u64, u64),
{
    let mut file = std::fs::File::open(path)?;
    let total = file.metadata()?.len();
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut processed: u64 = 0;

    let hash = match algorithm {
        ChecksumAlgorithm::Md5 => {
            let mut h = md5::Md5::new();
            hash_loop(
                &mut file,
                &mut buf,
                total,
                cancel,
                &mut processed,
                &mut on_progress,
                |s| h.update(s),
            )?;
            hex::encode(h.finalize())
        }
        ChecksumAlgorithm::Sha1 => {
            let mut h = sha1::Sha1::new();
            hash_loop(
                &mut file,
                &mut buf,
                total,
                cancel,
                &mut processed,
                &mut on_progress,
                |s| h.update(s),
            )?;
            hex::encode(h.finalize())
        }
        ChecksumAlgorithm::Sha256 => {
            let mut h = sha2::Sha256::new();
            hash_loop(
                &mut file,
                &mut buf,
                total,
                cancel,
                &mut processed,
                &mut on_progress,
                |s| h.update(s),
            )?;
            hex::encode(h.finalize())
        }
        ChecksumAlgorithm::Sha512 => {
            let mut h = sha2::Sha512::new();
            hash_loop(
                &mut file,
                &mut buf,
                total,
                cancel,
                &mut processed,
                &mut on_progress,
                |s| h.update(s),
            )?;
            hex::encode(h.finalize())
        }
        ChecksumAlgorithm::Blake3 => {
            let mut h = blake3::Hasher::new();
            hash_loop(
                &mut file,
                &mut buf,
                total,
                cancel,
                &mut processed,
                &mut on_progress,
                |s| {
                    h.update(s);
                },
            )?;
            h.finalize().to_hex().to_string()
        }
    };

    on_progress(total, total);
    Ok(ChecksumResult {
        algorithm,
        hash,
        file_size: total,
        expected: None,
        matched: None,
    })
}

fn hash_loop<F, U>(
    file: &mut std::fs::File,
    buf: &mut [u8],
    total: u64,
    cancel: Option<&CancellationToken>,
    processed: &mut u64,
    on_progress: &mut F,
    mut update: U,
) -> Result<(), ChecksumError>
where
    F: FnMut(u64, u64),
    U: FnMut(&[u8]),
{
    loop {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(ChecksumError::Cancelled);
        }
        let n = file.read(buf)?;
        if n == 0 {
            break;
        }
        update(&buf[..n]);
        *processed += n as u64;
        on_progress(*processed, total);
    }
    Ok(())
}

pub async fn compute_file_checksum<F>(
    path: std::path::PathBuf,
    algorithm: ChecksumAlgorithm,
    cancel: Option<CancellationToken>,
    on_progress: F,
) -> Result<ChecksumResult, ChecksumError>
where
    F: FnMut(u64, u64) + Send + 'static,
{
    crate::core::blocking::spawn_blocking(move || {
        compute_file_checksum_sync(&path, algorithm, cancel.as_ref(), on_progress)
    })
    .await
    .map_err(|e| ChecksumError::Io(std::io::Error::other(e.to_string())))?
}

pub async fn verify_file_checksum<F>(
    path: std::path::PathBuf,
    expected_raw: &str,
    algorithm_hint: Option<ChecksumAlgorithm>,
    cancel: Option<CancellationToken>,
    on_progress: F,
) -> Result<ChecksumResult, ChecksumError>
where
    F: FnMut(u64, u64) + Send + 'static,
{
    let parsed = parse_expected_checksum(expected_raw)?;
    let algorithm = algorithm_hint
        .or(parsed.algorithm)
        .ok_or_else(|| ChecksumError::UnsupportedAlgorithm("auto".into()))?;
    let mut res = compute_file_checksum(path, algorithm, cancel, on_progress).await?;
    let matched = res.hash.eq_ignore_ascii_case(&parsed.hex);
    res.expected = Some(parsed.hex);
    res.matched = Some(matched);
    Ok(res)
}

#[cfg(test)]
mod tests {
    #[test]
    fn streaming_sha256_preserves_lowercase_hex_and_byte_count() {
        let (hash, bytes) = super::sha256_reader(&b"abc"[..]).unwrap();
        assert_eq!(bytes, 3);
        assert_eq!(
            hash,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    use super::*;

    #[test]
    fn parses_multiple_checksum_paste_formats() {
        let sha256 = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let p1 = parse_expected_checksum(sha256).unwrap();
        assert_eq!(p1.algorithm, Some(ChecksumAlgorithm::Sha256));
        assert_eq!(p1.hex, sha256);

        let p2 =
            parse_expected_checksum(&format!("{}  ubuntu.iso", sha256.to_uppercase())).unwrap();
        assert_eq!(p2.algorithm, Some(ChecksumAlgorithm::Sha256));
        assert_eq!(p2.hex, sha256);

        let p3 = parse_expected_checksum(&format!("sha256:{}", sha256)).unwrap();
        assert_eq!(p3.algorithm, Some(ChecksumAlgorithm::Sha256));
        assert_eq!(p3.hex, sha256);

        let p4 = parse_expected_checksum(&format!("SHA256 (archive.tar.gz) = {}", sha256)).unwrap();
        assert_eq!(p4.algorithm, Some(ChecksumAlgorithm::Sha256));
        assert_eq!(p4.hex, sha256);

        let md5 = "d41d8cd98f00b204e9800998ecf8427e";
        let p5 = parse_expected_checksum(md5).unwrap();
        assert_eq!(p5.algorithm, Some(ChecksumAlgorithm::Md5));
    }

    #[test]
    fn rejects_invalid_checksums() {
        assert!(parse_expected_checksum("").is_err());
        assert!(parse_expected_checksum("not-hex-at-all").is_err());
        assert!(parse_expected_checksum("sha256:d41d8cd98f00b204e9800998ecf8427e").is_err());
    }

    #[tokio::test]
    async fn computes_and_verifies_known_hashes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("hello.txt");
        std::fs::write(&file, b"hello world").unwrap();

        let expected_sha256 = "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9";
        let expected_md5 = "5eb63bbbe01eeed093cb22bb8f5acdc3";

        let res = verify_file_checksum(file.clone(), expected_sha256, None, None, |_, _| {})
            .await
            .unwrap();
        assert_eq!(res.algorithm, ChecksumAlgorithm::Sha256);
        assert_eq!(res.matched, Some(true));
        assert_eq!(res.file_size, 11);

        let md5_res = compute_file_checksum(file.clone(), ChecksumAlgorithm::Md5, None, |_, _| {})
            .await
            .unwrap();
        assert_eq!(md5_res.hash, expected_md5);

        let mismatch = verify_file_checksum(
            file,
            "0000000000000000000000000000000000000000000000000000000000000000",
            Some(ChecksumAlgorithm::Sha256),
            None,
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(mismatch.matched, Some(false));
    }

    #[tokio::test]
    async fn cancels_checksum_computation() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("data.bin");
        std::fs::write(&file, vec![1u8; 64]).unwrap();
        let token = CancellationToken::new();
        token.cancel();
        let err = compute_file_checksum(file, ChecksumAlgorithm::Sha256, Some(token), |_, _| {})
            .await
            .unwrap_err();
        assert!(matches!(err, ChecksumError::Cancelled));
    }
}
