use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const DEFAULT_MAX_EXPANDED_URLS: usize = 500;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TemplateError {
    #[error("empty url template")]
    Empty,
    #[error("pattern expands to {total} URLs, exceeding limit of {limit}")]
    TooManyUrls { total: usize, limit: usize },
    #[error("invalid range token: {0}")]
    InvalidRange(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateExpansion {
    pub urls: Vec<String>,
    pub total_count: usize,
    pub has_tokens: bool,
}

#[derive(Debug, Clone)]
enum Segment {
    Literal(String),
    Choices(Vec<String>),
}

pub fn has_template_tokens(pattern: &str) -> bool {
    parse_segments(pattern)
        .map(|segs| segs.iter().any(|s| matches!(s, Segment::Choices(_))))
        .unwrap_or(false)
}

pub fn expand_url_template(
    pattern: &str,
    max_urls: usize,
) -> Result<TemplateExpansion, TemplateError> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return Err(TemplateError::Empty);
    }
    let limit = max_urls.max(1);
    let segments = parse_segments(trimmed)?;
    let has_tokens = segments.iter().any(|s| matches!(s, Segment::Choices(_)));

    let mut total: usize = 1;
    for seg in &segments {
        if let Segment::Choices(items) = seg {
            total = total.saturating_mul(items.len());
            if total > limit {
                return Err(TemplateError::TooManyUrls { total, limit });
            }
        }
    }

    let mut urls = vec![String::new()];
    for seg in segments {
        match seg {
            Segment::Literal(lit) => {
                for u in &mut urls {
                    u.push_str(&lit);
                }
            }
            Segment::Choices(items) => {
                let mut next = Vec::with_capacity(urls.len() * items.len());
                for prefix in &urls {
                    for item in &items {
                        let mut s = String::with_capacity(prefix.len() + item.len());
                        s.push_str(prefix);
                        s.push_str(item);
                        next.push(s);
                    }
                }
                urls = next;
            }
        }
    }

    let total_count = urls.len();
    Ok(TemplateExpansion {
        urls,
        total_count,
        has_tokens,
    })
}

fn parse_segments(input: &str) -> Result<Vec<Segment>, TemplateError> {
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut lit = String::new();
    let mut segments = Vec::new();

    while i < bytes.len() {
        match bytes[i] {
            b'[' => {
                if let Some(close_rel) = input[i + 1..].find(']') {
                    let close = i + 1 + close_rel;
                    let inner = &input[i + 1..close];
                    if let Some(choices) = parse_bracket_range(inner)? {
                        if !lit.is_empty() {
                            segments.push(Segment::Literal(std::mem::take(&mut lit)));
                        }
                        segments.push(Segment::Choices(choices));
                        i = close + 1;
                        continue;
                    }
                }
                lit.push('[');
                i += 1;
            }
            b'{' => {
                if let Some(close_rel) = input[i + 1..].find('}') {
                    let close = i + 1 + close_rel;
                    let inner = &input[i + 1..close];
                    if inner.contains(',') {
                        let choices: Vec<String> =
                            inner.split(',').map(|s| s.trim().to_string()).collect();
                        if choices.len() >= 2 && choices.iter().all(|c| !c.is_empty()) {
                            if !lit.is_empty() {
                                segments.push(Segment::Literal(std::mem::take(&mut lit)));
                            }
                            segments.push(Segment::Choices(choices));
                            i = close + 1;
                            continue;
                        }
                    }
                }
                lit.push('{');
                i += 1;
            }
            _ => {
                let ch = input[i..].chars().next().unwrap();
                lit.push(ch);
                i += ch.len_utf8();
            }
        }
    }

    if !lit.is_empty() {
        segments.push(Segment::Literal(lit));
    }
    Ok(segments)
}

fn parse_bracket_range(inner: &str) -> Result<Option<Vec<String>>, TemplateError> {
    let trimmed = inner.trim();
    let Some((range_part, step_part)) = (match trimmed.split_once(':') {
        Some((r, s)) => Some((r.trim(), Some(s.trim()))),
        None => Some((trimmed, None)),
    }) else {
        return Ok(None);
    };

    let Some((start_str, end_str)) = range_part.split_once('-') else {
        return Ok(None);
    };
    let start_str = start_str.trim();
    let end_str = end_str.trim();
    if start_str.is_empty() || end_str.is_empty() {
        return Ok(None);
    }

    let step: usize = match step_part {
        Some(s) => {
            let parsed = s
                .parse::<usize>()
                .map_err(|_| TemplateError::InvalidRange(inner.to_string()))?;
            if parsed == 0 {
                return Err(TemplateError::InvalidRange(inner.to_string()));
            }
            parsed
        }
        None => 1,
    };

    if start_str.bytes().all(|b| b.is_ascii_digit()) && end_str.bytes().all(|b| b.is_ascii_digit())
    {
        let start = start_str
            .parse::<u64>()
            .map_err(|_| TemplateError::InvalidRange(inner.to_string()))?;
        let end = end_str
            .parse::<u64>()
            .map_err(|_| TemplateError::InvalidRange(inner.to_string()))?;
        let pad_width = if (start_str.len() > 1 && start_str.starts_with('0'))
            || (end_str.len() > 1 && end_str.starts_with('0'))
        {
            start_str.len().max(end_str.len())
        } else {
            0
        };

        let mut out = Vec::new();
        let step_u64 = step as u64;
        if start <= end {
            let mut v = start;
            while v <= end {
                out.push(format_num(v, pad_width));
                if out.len() > 10_000 {
                    return Err(TemplateError::TooManyUrls {
                        total: out.len(),
                        limit: 10_000,
                    });
                }
                match v.checked_add(step_u64) {
                    Some(next) => v = next,
                    None => break,
                }
            }
        } else {
            let mut v = start;
            loop {
                out.push(format_num(v, pad_width));
                if out.len() > 10_000 {
                    return Err(TemplateError::TooManyUrls {
                        total: out.len(),
                        limit: 10_000,
                    });
                }
                if v < end + step_u64 {
                    break;
                }
                v -= step_u64;
            }
        }
        return Ok(Some(out));
    }

    if start_str.len() == 1 && end_str.len() == 1 {
        let a = start_str.as_bytes()[0];
        let b = end_str.as_bytes()[0];
        let same_case = (a.is_ascii_lowercase() && b.is_ascii_lowercase())
            || (a.is_ascii_uppercase() && b.is_ascii_uppercase());
        if same_case {
            let mut out = Vec::new();
            if a <= b {
                let mut c = a;
                while c <= b {
                    out.push((c as char).to_string());
                    c = c.saturating_add(step as u8);
                    if step as u8 == 0 || c > b {
                        break;
                    }
                }
            } else {
                let mut c = a;
                loop {
                    out.push((c as char).to_string());
                    if c < b + (step as u8) {
                        break;
                    }
                    c -= step as u8;
                }
            }
            return Ok(Some(out));
        }
    }

    Ok(None)
}

fn format_num(val: u64, pad_width: usize) -> String {
    if pad_width > 0 {
        format!("{:0width$}", val, width = pad_width)
    } else {
        val.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_zero_padded_numeric_ranges_and_steps() {
        let res = expand_url_template("https://cdn.example.com/ep[001-005:2].mp4", 100).unwrap();
        assert!(res.has_tokens);
        assert_eq!(
            res.urls,
            vec![
                "https://cdn.example.com/ep001.mp4",
                "https://cdn.example.com/ep003.mp4",
                "https://cdn.example.com/ep005.mp4",
            ]
        );
    }

    #[test]
    fn expands_alpha_and_brace_cartesian_product() {
        let res = expand_url_template("https://example.com/[a-b].{mp4,vtt}", 100).unwrap();
        assert_eq!(
            res.urls,
            vec![
                "https://example.com/a.mp4",
                "https://example.com/a.vtt",
                "https://example.com/b.mp4",
                "https://example.com/b.vtt",
            ]
        );
    }

    #[test]
    fn leaves_ipv6_urls_untouched() {
        let url = "http://[::1]:8080/file.bin";
        assert!(!has_template_tokens(url));
        let res = expand_url_template(url, 100).unwrap();
        assert!(!res.has_tokens);
        assert_eq!(res.urls, vec![url]);
    }

    #[test]
    fn rejects_excessive_expansion_without_allocating() {
        let err = expand_url_template("https://example.com/[1-100]/[1-100].jpg", 500).unwrap_err();
        assert_eq!(
            err,
            TemplateError::TooManyUrls {
                total: 10_000,
                limit: 500
            }
        );
    }

    #[test]
    fn rejects_zero_step() {
        let err = expand_url_template("https://example.com/[1-5:0].jpg", 100).unwrap_err();
        assert!(matches!(err, TemplateError::InvalidRange(_)));
    }
}
