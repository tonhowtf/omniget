use url::Url;

pub fn is_vimeo_playlist_json_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    let path = parsed.path().to_ascii_lowercase();
    let is_json = path.ends_with("/playlist.json") || path.ends_with("/master.json");
    if !is_json {
        return false;
    }
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    host.contains("vimeocdn.com") || host.contains("vimeo.com") || path.contains("/v2/playlist/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_vimeo_playlist_json_urls() {
        assert!(is_vimeo_playlist_json_url(
            "https://skyfire.vimeocdn.com/v2/playlist/av/primary/playlist.json?omit=av1"
        ));
        assert!(is_vimeo_playlist_json_url(
            "https://123vod-adaptive.akamaized.net/v2/playlist/abc/master.json"
        ));
        assert!(!is_vimeo_playlist_json_url(
            "https://example.com/api/data.json"
        ));
    }
}
