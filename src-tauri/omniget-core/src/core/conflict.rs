use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const COMPOUND_EXTENSIONS: &[&str] = &[
    ".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tar.lz4", ".tar.lz", ".tar.br",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    #[default]
    KeepBoth,
    OverwriteTrash,
    Overwrite,
    Skip,
}

impl ConflictPolicy {
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "overwrite_trash" | "trash" | "overwrite" => Self::OverwriteTrash,
            "overwrite_direct" | "force_overwrite" => Self::Overwrite,
            "skip" => Self::Skip,
            _ => Self::KeepBoth,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::KeepBoth => "keep_both",
            Self::OverwriteTrash => "overwrite_trash",
            Self::Overwrite => "overwrite",
            Self::Skip => "skip",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictResolution {
    UsePath(PathBuf),
    SkipExisting(PathBuf),
}

pub fn split_stem_ext(filename: &str) -> (&str, &str) {
    let lower = filename.to_ascii_lowercase();
    for compound in COMPOUND_EXTENSIONS {
        if lower.ends_with(compound) && filename.len() > compound.len() {
            let cut = filename.len() - compound.len();
            return (&filename[..cut], &filename[cut..]);
        }
    }
    if let Some((stem, ext)) = filename.rsplit_once('.') {
        if !stem.is_empty() && !ext.is_empty() && ext.len() <= 12 {
            let cut = stem.len();
            return (&filename[..cut], &filename[cut..]);
        }
    }
    (filename, "")
}

pub fn numbered_path(wanted: &Path, index: usize) -> PathBuf {
    let Some(name) = wanted.file_name().and_then(|n| n.to_str()) else {
        return wanted.to_path_buf();
    };
    let (stem, ext) = split_stem_ext(name);
    let candidate_name = format!("{} ({}){}", stem, index, ext);
    wanted.with_file_name(candidate_name)
}

pub fn next_available_path(wanted: &Path) -> PathBuf {
    if !wanted.exists() {
        return wanted.to_path_buf();
    }
    let mut n = 2usize;
    loop {
        let candidate = numbered_path(wanted, n);
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

pub fn resolve_output_path(wanted: PathBuf, policy: ConflictPolicy) -> ConflictResolution {
    if !wanted.exists() {
        return ConflictResolution::UsePath(wanted);
    }
    match policy {
        ConflictPolicy::KeepBoth => ConflictResolution::UsePath(next_available_path(&wanted)),
        ConflictPolicy::Skip => ConflictResolution::SkipExisting(wanted),
        ConflictPolicy::Overwrite => ConflictResolution::UsePath(wanted),
        ConflictPolicy::OverwriteTrash => match crate::core::recycle_bin::move_to_trash(&wanted) {
            Ok(()) => ConflictResolution::UsePath(wanted),
            Err(err) => {
                tracing::warn!(
                    "[conflict] moving {:?} to trash failed ({}); falling back to keep_both",
                    wanted,
                    err
                );
                ConflictResolution::UsePath(next_available_path(&wanted))
            }
        },
    }
}

pub(crate) fn sanitize_portable(name: &str) -> String {
    sanitize_filename::sanitize_with_options(
        name,
        sanitize_filename::Options {
            windows: false,
            ..Default::default()
        },
    )
}

pub(crate) fn is_windows_device_name(name: &str) -> bool {
    let first = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    match first.as_bytes() {
        b"CON" | b"PRN" | b"AUX" | b"NUL" => true,
        [b'C', b'O', b'M', digit] | [b'L', b'P', b'T', digit] => digit.is_ascii_digit(),
        _ => false,
    }
}

pub fn sanitize_windows_reserved(name: &str) -> String {
    let sanitized = sanitize_portable(name);
    let named = if is_windows_device_name(&sanitized) {
        format!("_{}", sanitized)
    } else {
        sanitized
    };
    sanitize_filename::sanitize(named)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_compound_archive_extensions_when_numbering() {
        let p = Path::new("/tmp/release.tar.gz");
        assert_eq!(
            numbered_path(p, 2),
            PathBuf::from("/tmp/release (2).tar.gz")
        );
        let p2 = Path::new("/tmp/backup.tar.zst");
        assert_eq!(
            numbered_path(p2, 3),
            PathBuf::from("/tmp/backup (3).tar.zst")
        );
        let p3 = Path::new("/tmp/report.pdf");
        assert_eq!(numbered_path(p3, 2), PathBuf::from("/tmp/report (2).pdf"));
        let p4 = Path::new("/tmp/README");
        assert_eq!(numbered_path(p4, 2), PathBuf::from("/tmp/README (2)"));
    }

    #[test]
    fn resolves_keep_both_skip_and_overwrite_policies() {
        let dir = tempfile::tempdir().unwrap();
        let wanted = dir.path().join("archive.tar.gz");
        assert_eq!(
            resolve_output_path(wanted.clone(), ConflictPolicy::KeepBoth),
            ConflictResolution::UsePath(wanted.clone())
        );

        std::fs::write(&wanted, b"existing").unwrap();
        assert_eq!(
            resolve_output_path(wanted.clone(), ConflictPolicy::KeepBoth),
            ConflictResolution::UsePath(dir.path().join("archive (2).tar.gz"))
        );
        assert_eq!(
            resolve_output_path(wanted.clone(), ConflictPolicy::Skip),
            ConflictResolution::SkipExisting(wanted.clone())
        );
        assert_eq!(
            resolve_output_path(wanted.clone(), ConflictPolicy::Overwrite),
            ConflictResolution::UsePath(wanted)
        );
    }

    #[test]
    fn prefixes_windows_reserved_device_names() {
        assert_eq!(sanitize_windows_reserved("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_windows_reserved("nul.tar.gz"), "_nul.tar.gz");
        assert_eq!(sanitize_windows_reserved("report.pdf"), "report.pdf");
        assert_eq!(sanitize_windows_reserved("CON.min.js"), "_CON.min.js");
        assert_eq!(sanitize_windows_reserved("lpt0"), "_lpt0");
        assert_eq!(sanitize_windows_reserved("console.log"), "console.log");
        assert_eq!(sanitize_windows_reserved("com10.txt"), "com10.txt");
    }
}
