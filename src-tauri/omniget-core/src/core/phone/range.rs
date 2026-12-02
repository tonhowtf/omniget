#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeOutcome {
    Full,
    Partial { start: u64, end: u64 },
    Unsatisfiable,
}

pub fn etag(size: u64, modified_ms: u128) -> String {
    format!("\"{size:x}-{modified_ms:x}\"")
}

fn strip_weak(tag: &str) -> &str {
    tag.trim().trim_start_matches("W/")
}

pub fn resolve(
    range: Option<&str>,
    if_range: Option<&str>,
    etag: &str,
    total: u64,
) -> RangeOutcome {
    let Some(spec) = range.and_then(|r| r.trim().strip_prefix("bytes=")) else {
        return RangeOutcome::Full;
    };
    if if_range.is_some_and(|tag| strip_weak(tag) != strip_weak(etag)) {
        return RangeOutcome::Full;
    }
    if spec.contains(',') {
        return RangeOutcome::Full;
    }
    let Some((first, last)) = spec.split_once('-') else {
        return RangeOutcome::Full;
    };
    let (first, last) = (first.trim(), last.trim());
    if first.is_empty() {
        let Ok(suffix) = last.parse::<u64>() else {
            return RangeOutcome::Full;
        };
        if suffix == 0 || total == 0 {
            return RangeOutcome::Unsatisfiable;
        }
        return RangeOutcome::Partial {
            start: total.saturating_sub(suffix),
            end: total - 1,
        };
    }
    let Ok(start) = first.parse::<u64>() else {
        return RangeOutcome::Full;
    };
    if start >= total {
        return RangeOutcome::Unsatisfiable;
    }
    let end = if last.is_empty() {
        total - 1
    } else {
        match last.parse::<u64>() {
            Ok(end) => end.min(total - 1),
            Err(_) => return RangeOutcome::Full,
        }
    };
    if end < start {
        return RangeOutcome::Full;
    }
    RangeOutcome::Partial { start, end }
}

pub fn content_disposition(title: &str, extension: &str) -> String {
    let ext: String = extension
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase();
    let stem: String = title
        .chars()
        .filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c))
        .take(120)
        .collect();
    let stem = stem.trim().trim_matches('.');
    let stem = if stem.is_empty() { "download" } else { stem };
    let full = if ext.is_empty() {
        stem.to_string()
    } else {
        format!("{stem}.{ext}")
    };
    let ascii: String = full
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " ._-()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!(
        "attachment; filename=\"{ascii}\"; filename*=UTF-8''{}",
        urlencoding::encode(&full)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAG: &str = "\"10-abc\"";

    #[test]
    fn no_range_serves_the_whole_file() {
        assert_eq!(resolve(None, None, TAG, 16), RangeOutcome::Full);
        assert_eq!(
            resolve(Some("items=0-1"), None, TAG, 16),
            RangeOutcome::Full
        );
    }

    #[test]
    fn closed_open_and_suffix_ranges() {
        assert_eq!(
            resolve(Some("bytes=4-9"), None, TAG, 16),
            RangeOutcome::Partial { start: 4, end: 9 }
        );
        assert_eq!(
            resolve(Some("bytes=12-"), None, TAG, 16),
            RangeOutcome::Partial { start: 12, end: 15 }
        );
        assert_eq!(
            resolve(Some("bytes=-4"), None, TAG, 16),
            RangeOutcome::Partial { start: 12, end: 15 }
        );
        assert_eq!(
            resolve(Some("bytes=4-999"), None, TAG, 16),
            RangeOutcome::Partial { start: 4, end: 15 }
        );
    }

    #[test]
    fn a_resume_at_the_end_of_the_file_is_unsatisfiable() {
        assert_eq!(
            resolve(Some("bytes=16-"), Some(TAG), TAG, 16),
            RangeOutcome::Unsatisfiable
        );
        assert_eq!(
            resolve(Some("bytes=99-120"), None, TAG, 16),
            RangeOutcome::Unsatisfiable
        );
        assert_eq!(
            resolve(Some("bytes=0-"), None, TAG, 0),
            RangeOutcome::Unsatisfiable
        );
    }

    #[test]
    fn if_range_with_another_version_restarts_from_zero() {
        assert_eq!(
            resolve(Some("bytes=8-"), Some("\"other\""), TAG, 16),
            RangeOutcome::Full
        );
        assert_eq!(
            resolve(Some("bytes=8-"), Some(TAG), TAG, 16),
            RangeOutcome::Partial { start: 8, end: 15 }
        );
    }

    #[test]
    fn malformed_and_multi_ranges_fall_back_to_the_whole_file() {
        assert_eq!(
            resolve(Some("bytes=a-b"), None, TAG, 16),
            RangeOutcome::Full
        );
        assert_eq!(
            resolve(Some("bytes=0-1,4-5"), None, TAG, 16),
            RangeOutcome::Full
        );
        assert_eq!(
            resolve(Some("bytes=9-4"), None, TAG, 16),
            RangeOutcome::Full
        );
    }

    #[test]
    fn etag_changes_with_size_or_time() {
        assert_eq!(etag(16, 0xabc), "\"10-abc\"");
        assert_ne!(etag(16, 1), etag(17, 1));
        assert_ne!(etag(16, 1), etag(16, 2));
    }

    #[test]
    fn content_disposition_never_carries_separators() {
        let v = content_disposition("../../etc/pass\"wd\r\n", "MP4");
        assert_eq!(
            v,
            "attachment; filename=\"etcpasswd.mp4\"; filename*=UTF-8''etcpasswd.mp4"
        );
        let v = content_disposition("Vídeo novo", "mkv");
        assert!(v.contains("filename=\"V_deo novo.mkv\""));
        assert!(v.contains("filename*=UTF-8''V%C3%ADdeo%20novo.mkv"));
        assert!(content_disposition("", "").contains("filename=\"download\""));
    }
}
