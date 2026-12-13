use std::collections::HashMap;

use omniget_core::models::settings::HeaderPreset;
use serde::{Deserialize, Serialize};

const COMPOUND_EXTENSIONS: &[&str] = &["tar.gz", "tar.xz", "tar.bz2", "tar.zst", "tar.lz4"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Condition {
    HostIs { value: String },
    UrlContains { value: String },
    PlatformIs { value: String },
    ExtensionIs { value: String },
}

impl Condition {
    pub fn matches(&self, url: &str, platform: Option<&str>) -> bool {
        match self {
            Condition::HostIs { value } => host_of(url)
                .is_some_and(|h| h.eq_ignore_ascii_case(value.trim_start_matches("www."))),
            Condition::UrlContains { value } => url.to_lowercase().contains(&value.to_lowercase()),
            Condition::PlatformIs { value } => {
                platform.is_some_and(|p| p.eq_ignore_ascii_case(value))
            }
            Condition::ExtensionIs { value } => {
                let Some((compound, single)) = extensions_of(url) else {
                    return false;
                };
                value
                    .split([',', ';', ' '])
                    .map(|tok| tok.trim().trim_start_matches('.').to_ascii_lowercase())
                    .filter(|tok| !tok.is_empty())
                    .any(|tok| tok == compound || tok == single)
            }
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Actions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitles: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_connections: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_cap_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Rule {
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    pub name: String,
    pub when: Condition,
    pub then: Actions,
}

fn default_enabled() -> bool {
    true
}

pub fn host_of(url: &str) -> Option<String> {
    let after_scheme = url.split("://").nth(1).unwrap_or(url);
    let host = after_scheme
        .split(['/', '?', '#'])
        .next()?
        .split('@')
        .next_back()?
        .split(':')
        .next()?;
    if host.is_empty() {
        return None;
    }
    Some(host.trim_start_matches("www.").to_lowercase())
}

pub fn extensions_of(url: &str) -> Option<(String, String)> {
    let without_query = url.split(['?', '#']).next().unwrap_or(url);
    let last_seg = without_query.rsplit('/').next()?;
    if last_seg.is_empty() || !last_seg.contains('.') {
        return None;
    }
    let lower = last_seg.to_ascii_lowercase();
    let single = lower
        .rsplit('.')
        .next()
        .filter(|e| !e.is_empty() && e.len() <= 16 && e.chars().all(|c| c.is_ascii_alphanumeric()))?
        .to_string();
    for compound in COMPOUND_EXTENSIONS {
        let suffix = format!(".{compound}");
        if lower.ends_with(&suffix) {
            return Some(((*compound).to_string(), single));
        }
    }
    Some((single.clone(), single))
}

pub fn host_matches_pattern(host: &str, pattern: &str) -> bool {
    let pat = pattern.trim().to_ascii_lowercase();
    if pat.is_empty() {
        return false;
    }
    let h = host.to_ascii_lowercase();
    if let Some(suffix) = pat.strip_prefix("*.") {
        h == suffix || h.ends_with(&format!(".{suffix}"))
    } else {
        h == pat || h.trim_start_matches("www.") == pat.trim_start_matches("www.")
    }
}

pub fn resolve_header_presets(
    presets: &[HeaderPreset],
    url: &str,
    explicit_preset_name: Option<&str>,
    existing: Option<HashMap<String, String>>,
) -> Option<HashMap<String, String>> {
    let host = host_of(url);
    let mut merged = existing.unwrap_or_default();
    let has_key =
        |map: &HashMap<String, String>, key: &str| map.keys().any(|k| k.eq_ignore_ascii_case(key));

    for preset in presets {
        let by_host = host
            .as_deref()
            .is_some_and(|h| host_matches_pattern(h, &preset.host_pattern));
        let by_name = explicit_preset_name
            .is_some_and(|wanted| preset.name.eq_ignore_ascii_case(wanted.trim()));
        if by_host || by_name {
            for (k, v) in &preset.headers {
                if !k.trim().is_empty() && !has_key(&merged, k) {
                    merged.insert(k.clone(), v.clone());
                }
            }
        }
    }

    if merged.is_empty() {
        None
    } else {
        Some(merged)
    }
}

pub fn first_match<'a>(rules: &'a [Rule], url: &str, platform: Option<&str>) -> Option<&'a Rule> {
    rules
        .iter()
        .filter(|r| r.enabled)
        .find(|r| r.when.matches(url, platform))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_rule_matches_single_compound_and_lists() {
        let cond = Condition::ExtensionIs {
            value: ".iso, tar.gz; zip".into(),
        };
        assert!(cond.matches("https://mirror.example.org/ubuntu-24.04.ISO?dl=1", None));
        assert!(cond.matches("https://mirror.example.org/archive.tar.gz", None));
        assert!(cond.matches("https://mirror.example.org/pack.zip#frag", None));
        assert!(!cond.matches("https://mirror.example.org/video.mp4", None));
        assert!(!cond.matches("https://mirror.example.org/noext", None));
    }

    #[test]
    fn header_presets_match_host_and_name_without_overwriting_existing() {
        let presets = vec![
            HeaderPreset {
                name: "cdn-auth".into(),
                host_pattern: "*.cdn.example.com".into(),
                headers: vec![
                    ("Authorization".into(), "Bearer preset".into()),
                    ("X-Custom".into(), "1".into()),
                ],
                user_agent: String::new(),
            },
            HeaderPreset {
                name: "explicit-only".into(),
                host_pattern: String::new(),
                headers: vec![("X-Rule".into(), "yes".into())],
                user_agent: String::new(),
            },
        ];
        let existing = HashMap::from([("authorization".into(), "Bearer override".into())]);
        let resolved = resolve_header_presets(
            &presets,
            "https://edge1.cdn.example.com/file.bin",
            Some("explicit-only"),
            Some(existing),
        )
        .unwrap();
        assert_eq!(
            resolved.get("authorization").map(String::as_str),
            Some("Bearer override")
        );
        assert_eq!(resolved.get("X-Custom").map(String::as_str), Some("1"));
        assert_eq!(resolved.get("X-Rule").map(String::as_str), Some("yes"));
    }
}
