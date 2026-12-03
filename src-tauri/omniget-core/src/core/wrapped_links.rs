use base64::Engine;

const MAX_UNWRAP_DEPTH: usize = 3;

pub fn is_wrapped_link(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    lower.starts_with("thunder://")
        || lower.starts_with("flashget://")
        || lower.starts_with("qqdl://")
}

pub fn unwrap_link(raw: &str) -> Option<String> {
    let mut current = raw.trim().to_string();
    let mut unwrapped_any = false;

    for _ in 0..MAX_UNWRAP_DEPTH {
        let Some(next) = unwrap_once(&current) else {
            break;
        };
        current = next;
        unwrapped_any = true;
    }

    if !unwrapped_any {
        return None;
    }

    let parsed = url::Url::parse(&current).ok()?;
    if matches!(
        parsed.scheme(),
        "http" | "https" | "ftp" | "ftps" | "magnet"
    ) {
        Some(current)
    } else {
        None
    }
}

fn unwrap_once(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let (scheme, payload) = trimmed.split_once("://")?;
    let scheme_lower = scheme.to_ascii_lowercase();

    match scheme_lower.as_str() {
        "thunder" => {
            let clean = payload.trim_end_matches('/').split('&').next()?;
            let decoded = decode_base64_text(clean)?;
            let inner = decoded
                .strip_prefix("AA")
                .and_then(|s| s.strip_suffix("ZZ"))
                .unwrap_or(&decoded)
                .trim();
            (!inner.is_empty()).then(|| inner.to_string())
        }
        "flashget" => {
            let clean = payload.trim_end_matches('/').split('&').next()?;
            let decoded = decode_base64_text(clean)?;
            let inner = decoded
                .strip_prefix("[FLASHGET]")
                .and_then(|s| s.strip_suffix("[/FLASHGET]"))
                .or_else(|| {
                    decoded
                        .strip_prefix("[FLASHGET]")
                        .and_then(|s| s.strip_suffix("[FLASHGET]"))
                })
                .unwrap_or(&decoded)
                .trim();
            (!inner.is_empty()).then(|| inner.to_string())
        }
        "qqdl" => {
            let clean = payload.trim_end_matches('/').split('&').next()?;
            let decoded = decode_base64_text(clean)?;
            let inner = decoded.trim();
            (!inner.is_empty()).then(|| inner.to_string())
        }
        _ => None,
    }
}

fn decode_base64_text(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(trimmed))
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(trimmed))
        .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(trimmed))
        .ok()?;

    if let Ok(utf8) = std::str::from_utf8(&bytes) {
        return Some(utf8.to_string());
    }
    let (cow, _, had_errors) = encoding_rs::GBK.decode(&bytes);
    if had_errors {
        None
    } else {
        Some(cow.into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    #[test]
    fn unwraps_thunder_flashget_and_qqdl_links() {
        let target = "https://cdn.example.com/archive.zip";

        let thunder_b64 =
            base64::engine::general_purpose::STANDARD.encode(format!("AA{}ZZ", target));
        let thunder = format!("thunder://{}", thunder_b64);
        assert!(is_wrapped_link(&thunder));
        assert_eq!(unwrap_link(&thunder).as_deref(), Some(target));

        let fg_b64 = base64::engine::general_purpose::STANDARD
            .encode(format!("[FLASHGET]{}[/FLASHGET]", target));
        let fg = format!("Flashget://{}&12345", fg_b64);
        assert!(is_wrapped_link(&fg));
        assert_eq!(unwrap_link(&fg).as_deref(), Some(target));

        let qq_b64 = base64::engine::general_purpose::STANDARD_NO_PAD.encode(target);
        let qq = format!("qqdl://{}", qq_b64);
        assert_eq!(unwrap_link(&qq).as_deref(), Some(target));
    }

    #[test]
    fn unwraps_nested_wrapped_links_up_to_limit() {
        let target = "https://example.com/file.bin";
        let inner = format!(
            "qqdl://{}",
            base64::engine::general_purpose::STANDARD.encode(target)
        );
        let outer = format!(
            "thunder://{}",
            base64::engine::general_purpose::STANDARD.encode(format!("AA{}ZZ", inner))
        );
        assert_eq!(unwrap_link(&outer).as_deref(), Some(target));
    }

    #[test]
    fn rejects_unsafe_unwrapped_schemes() {
        let bad = format!(
            "thunder://{}",
            base64::engine::general_purpose::STANDARD.encode("AAfile:///etc/passwdZZ")
        );
        assert_eq!(unwrap_link(&bad), None);

        let js = format!(
            "qqdl://{}",
            base64::engine::general_purpose::STANDARD.encode("javascript:alert(1)")
        );
        assert_eq!(unwrap_link(&js), None);
    }

    #[test]
    fn non_wrapped_url_returns_none() {
        assert!(!is_wrapped_link("https://example.com/a.zip"));
        assert_eq!(unwrap_link("https://example.com/a.zip"), None);
    }
}
