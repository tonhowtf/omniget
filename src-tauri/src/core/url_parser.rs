use crate::platforms::Platform;

#[derive(Debug, Clone)]
pub struct ParsedUrl {
    pub platform: Platform,
    pub url: String,
    pub content_id: Option<String>,
    pub content_type: ParsedContentType,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ParsedContentType {
    Video,
    Audio,
    Image,
    Post,
    Profile,
    Playlist,
    Clip,
    Reel,
    Story,
    Unsupported,
    Short,
    Unknown,
}

impl ParsedContentType {
    pub fn is_supported(&self) -> bool {
        !matches!(self, Self::Story | Self::Unsupported)
    }
}

pub fn parse_url(url_str: &str) -> Option<ParsedUrl> {
    let unwrapped = omniget_core::core::wrapped_links::unwrap_link(url_str)
        .unwrap_or_else(|| url_str.to_string());
    let url_str = unwrapped.as_str();
    if omniget_core::core::platform_optout::is_opted_out(url_str) {
        return None;
    }
    let platform = Platform::from_url(url_str)?;
    let parsed = url::Url::parse(url_str).ok()?;
    let path = parsed.path();
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    let (content_id, content_type) = match platform {
        Platform::YouTube => parse_youtube(&parsed, &segments),
        Platform::Instagram => parse_instagram(&parsed),
        Platform::Threads => parse_threads(&segments),
        Platform::TikTok => parse_tiktok(&segments),
        Platform::Twitter => parse_twitter(&segments),
        Platform::Reddit => parse_reddit(&segments),
        Platform::Twitch => parse_twitch(&parsed, &segments),
        Platform::Pinterest => parse_pinterest(&segments),
        Platform::Bluesky => parse_bluesky(&segments),
        Platform::Telegram => parse_telegram(&segments),
        Platform::Vimeo => parse_vimeo(&segments),
        Platform::Bilibili => parse_bilibili(&segments),
        Platform::Other(ref name) => match name.as_str() {
            "douyin" => parse_douyin(&segments),
            "tencentvideo" => parse_tencent(&segments),
            "xiaohongshu" => parse_xiaohongshu(&segments),
            "arxiv" => (
                omniget_core::platforms::arxiv::parse_arxiv_url(url_str).map(|p| p.canonical()),
                ParsedContentType::Unknown,
            ),
            _ => (None, ParsedContentType::Unknown),
        },
    };

    Some(ParsedUrl {
        platform,
        url: url_str.to_string(),
        content_id,
        content_type,
    })
}

fn parse_youtube(parsed: &url::Url, segments: &[&str]) -> (Option<String>, ParsedContentType) {
    let list_id = parsed
        .query_pairs()
        .find(|(k, value)| k == "list" && !value.is_empty())
        .map(|(_, v)| v.into_owned());
    if let Some(v) = parsed
        .query_pairs()
        .find(|(k, value)| k == "v" && !value.is_empty())
        .map(|(_, v)| v.to_string())
    {
        if list_id.is_some() {
            return (Some(v), ParsedContentType::Playlist);
        }
        return (Some(v), ParsedContentType::Video);
    }

    if let Some(host) = parsed.host_str() {
        if host.contains("youtu.be") {
            let id = segments.first().map(|s| s.to_string());
            if list_id.is_some() {
                return (id, ParsedContentType::Playlist);
            }
            return (id, ParsedContentType::Video);
        }
    }

    if segments.first() == Some(&"shorts") {
        let id = segments.get(1).map(|s| s.to_string());
        return (id, ParsedContentType::Short);
    }

    if segments.first() == Some(&"live") {
        let id = segments.get(1).map(|s| s.to_string());
        return (id, ParsedContentType::Video);
    }

    if segments.first() == Some(&"playlist")
        || (segments.first() == Some(&"watch") && list_id.is_some())
    {
        return (list_id, ParsedContentType::Playlist);
    }

    if segments.first() == Some(&"channel")
        || segments.first() == Some(&"c")
        || segments
            .first()
            .map(|s| s.starts_with('@'))
            .unwrap_or(false)
    {
        let id = segments.first().map(|s| s.to_string());
        return (id, ParsedContentType::Profile);
    }

    (None, ParsedContentType::Unknown)
}

fn parse_instagram(url: &url::Url) -> (Option<String>, ParsedContentType) {
    use omniget_core::platforms::instagram::{parse_link, InstagramLink};
    match parse_link(url) {
        InstagramLink::Post(id) => (Some(id.to_owned()), ParsedContentType::Post),
        InstagramLink::Reel(id) => (Some(id.to_owned()), ParsedContentType::Reel),
        InstagramLink::Video(id) => (Some(id.to_owned()), ParsedContentType::Video),
        InstagramLink::Share(_) => (None, ParsedContentType::Unknown),
        InstagramLink::Story => (None, ParsedContentType::Story),
        InstagramLink::Unsupported => (None, ParsedContentType::Unsupported),
    }
}

fn parse_threads(segments: &[&str]) -> (Option<String>, ParsedContentType) {
    if segments.len() >= 3 && segments[0].starts_with('@') && segments[1] == "post" {
        let id = segments[2].to_string();
        return (Some(id), ParsedContentType::Post);
    }

    if segments.len() >= 2 && segments[0] == "t" {
        let id = segments[1].to_string();
        return (Some(id), ParsedContentType::Post);
    }

    if let Some(user) = segments.first() {
        if user.starts_with('@') {
            return (Some(user.to_string()), ParsedContentType::Profile);
        }
    }

    (None, ParsedContentType::Unknown)
}

fn parse_tiktok(segments: &[&str]) -> (Option<String>, ParsedContentType) {
    if let Some(user) = segments.first() {
        if user.starts_with('@') {
            if segments.get(1) == Some(&"video") {
                let id = segments.get(2).map(|s| s.to_string());
                return (id, ParsedContentType::Video);
            }
            return (Some(user.to_string()), ParsedContentType::Profile);
        }
    }

    let id = segments.first().map(|s| s.to_string());
    (id, ParsedContentType::Video)
}

fn parse_twitter(segments: &[&str]) -> (Option<String>, ParsedContentType) {
    if segments.len() >= 3 && segments.get(1) == Some(&"status") {
        let id = segments.get(2).map(|s| s.to_string());
        return (id, ParsedContentType::Post);
    }

    if let Some(user) = segments.first() {
        if !["search", "explore", "settings", "i"].contains(user) {
            return (Some(user.to_string()), ParsedContentType::Profile);
        }
    }

    (None, ParsedContentType::Unknown)
}

fn parse_reddit(segments: &[&str]) -> (Option<String>, ParsedContentType) {
    if segments.len() >= 4 && segments.first() == Some(&"r") && segments.get(2) == Some(&"comments")
    {
        let id = segments.get(3).map(|s| s.to_string());
        return (id, ParsedContentType::Post);
    }

    if segments.first() == Some(&"comments") {
        let id = segments.get(1).map(|s| s.to_string());
        return (id, ParsedContentType::Post);
    }

    if segments.first() == Some(&"video") {
        let id = segments.get(1).map(|s| s.to_string());
        return (id, ParsedContentType::Video);
    }

    if segments.first() == Some(&"r") {
        if segments.len() >= 4 && segments.get(2) == Some(&"s") {
            let share_id = segments.get(3).map(|s| s.to_string());
            return (share_id, ParsedContentType::Post);
        }
        let sub = segments.get(1).map(|s| s.to_string());
        return (sub, ParsedContentType::Profile);
    }

    let id = segments.first().map(|s| s.to_string());
    (id, ParsedContentType::Video)
}

fn parse_twitch(parsed: &url::Url, segments: &[&str]) -> (Option<String>, ParsedContentType) {
    if segments.first() == Some(&"videos") {
        let id = segments.get(1).map(|s| s.to_string());
        return (id, ParsedContentType::Video);
    }

    if let Some(host) = parsed.host_str() {
        if host.contains("clips.twitch.tv") {
            let id = segments.first().map(|s| s.to_string());
            return (id, ParsedContentType::Clip);
        }
    }

    if segments.len() >= 2 && segments.get(1) == Some(&"clip") {
        let id = segments.get(2).map(|s| s.to_string());
        return (id, ParsedContentType::Clip);
    }

    if let Some(channel) = segments.first() {
        if !["directory", "settings", "downloads"].contains(channel) {
            return (Some(channel.to_string()), ParsedContentType::Profile);
        }
    }

    (None, ParsedContentType::Unknown)
}

fn parse_pinterest(segments: &[&str]) -> (Option<String>, ParsedContentType) {
    if segments.first() == Some(&"pin") {
        let raw_id = segments.get(1).map(|s| {
            if s.contains("--") {
                s.split("--").last().unwrap_or(s).to_string()
            } else {
                s.to_string()
            }
        });
        return (raw_id, ParsedContentType::Image);
    }

    if segments.first() == Some(&"url_shortener") {
        let code = segments.get(1).map(|s| s.to_string());
        return (code, ParsedContentType::Unknown);
    }

    (None, ParsedContentType::Unknown)
}

fn parse_bluesky(segments: &[&str]) -> (Option<String>, ParsedContentType) {
    if segments.len() >= 4 && segments[0] == "profile" && segments[2] == "post" {
        let post_id = Some(segments[3].to_string());
        return (post_id, ParsedContentType::Post);
    }

    if segments.first() == Some(&"profile") {
        let user = segments.get(1).map(|s| s.to_string());
        return (user, ParsedContentType::Profile);
    }

    (None, ParsedContentType::Unknown)
}

fn parse_vimeo(segments: &[&str]) -> (Option<String>, ParsedContentType) {
    if let Some(id) = segments.first() {
        if id.chars().all(|c| c.is_ascii_digit()) {
            return (Some(id.to_string()), ParsedContentType::Video);
        }
    }
    (None, ParsedContentType::Unknown)
}

fn parse_bilibili(segments: &[&str]) -> (Option<String>, ParsedContentType) {
    if segments.first() == Some(&"video") {
        let id = segments.get(1).map(|s| s.to_string());
        return (id, ParsedContentType::Video);
    }
    (None, ParsedContentType::Unknown)
}

fn parse_telegram(segments: &[&str]) -> (Option<String>, ParsedContentType) {
    if segments.len() >= 2 {
        let channel = segments[0].to_string();
        if let Ok(msg_id) = segments[1].parse::<u64>() {
            return (
                Some(format!("{}/{}", channel, msg_id)),
                ParsedContentType::Post,
            );
        }
    }

    if let Some(channel) = segments.first() {
        if !["joinchat", "addstickers", "login", "share"].contains(channel) {
            return (Some(channel.to_string()), ParsedContentType::Profile);
        }
    }

    (None, ParsedContentType::Unknown)
}

fn parse_douyin(segments: &[&str]) -> (Option<String>, ParsedContentType) {
    if segments.len() >= 2 && segments[0] == "video" {
        return (Some(segments[1].to_string()), ParsedContentType::Video);
    }
    if segments.len() == 1 {
        return (Some(segments[0].to_string()), ParsedContentType::Video);
    }
    (None, ParsedContentType::Video)
}

fn parse_tencent(segments: &[&str]) -> (Option<String>, ParsedContentType) {
    for seg in segments {
        if seg.ends_with(".html") {
            let id = seg.trim_end_matches(".html");
            return (Some(id.to_string()), ParsedContentType::Video);
        }
    }
    (None, ParsedContentType::Video)
}

fn parse_xiaohongshu(segments: &[&str]) -> (Option<String>, ParsedContentType) {
    if segments.first() == Some(&"explore") {
        return (
            segments.get(1).map(|s| s.to_string()),
            ParsedContentType::Post,
        );
    }
    if segments.len() >= 3 && segments[0] == "discovery" && segments[1] == "item" {
        return (Some(segments[2].to_string()), ParsedContentType::Post);
    }
    (None, ParsedContentType::Post)
}

#[cfg(test)]
mod link_shape_tests {
    use super::*;

    fn kind(url: &str) -> ParsedContentType {
        parse_url(url).unwrap().content_type
    }

    #[test]
    fn live_format_link_is_a_video() {
        let parsed = parse_url("https://www.youtube.com/live/jNQXAC9IVRw").unwrap();
        assert_eq!(parsed.content_id.as_deref(), Some("jNQXAC9IVRw"));
        assert!(matches!(parsed.content_type, ParsedContentType::Video));
    }

    #[test]
    fn instagram_stories_and_highlights_are_not_downloadable_images() {
        for path in [
            "stories/example/123",
            "stories/highlights/456/",
            "STORIES/HIGHLIGHTS/789",
        ] {
            let parsed = parse_url(&format!("https://www.instagram.com/{path}")).unwrap();
            assert_eq!(parsed.content_type, ParsedContentType::Story);
            assert!(!parsed.content_type.is_supported());
            assert_eq!(parsed.content_id, None);
        }
        for (path, expected) in [
            ("p/ABC123", ParsedContentType::Post),
            ("p/ABC123/?img_index=2", ParsedContentType::Post),
            ("reel/ABC123", ParsedContentType::Reel),
        ] {
            let parsed = parse_url(&format!("https://www.instagram.com/{path}")).unwrap();
            assert_eq!(parsed.content_type, expected);
            assert!(parsed.content_type.is_supported());
            assert_eq!(parsed.content_id.as_deref(), Some("ABC123"));
        }
    }

    #[test]
    fn instagram_media_keeps_the_shortcode_with_or_without_a_profile_prefix() {
        for (path, kind) in [
            ("sample.name/p/aB_9-c/?img_index=2", ParsedContentType::Post),
            ("p/aB_9-c/embed/", ParsedContentType::Post),
            ("p/aB_9-c/embed/captioned/?v=1", ParsedContentType::Post),
            ("sample.name/reel/aB_9-c/embed/", ParsedContentType::Reel),
            ("sample_name/reel/aB_9-c/", ParsedContentType::Reel),
            ("REEL/aB_9-c", ParsedContentType::Reel),
            ("reels/aB_9-c/", ParsedContentType::Reel),
            ("tv/aB_9-c/", ParsedContentType::Video),
        ] {
            let parsed = parse_url(&format!("https://www.instagram.com/{path}")).unwrap();
            assert_eq!(parsed.content_type, kind, "{path}");
            assert!(parsed.content_type.is_supported());
            assert_eq!(parsed.content_id.as_deref(), Some("aB_9-c"));
        }
    }

    #[test]
    fn instagram_shares_require_resolution_and_non_media_links_are_not_queued() {
        for path in ["share/AbC/", "share/reel/AbC/"] {
            let parsed = parse_url(&format!("https://www.instagram.com/{path}")).unwrap();
            assert!(parsed.content_type.is_supported());
            assert_eq!(parsed.content_id, None);
        }
        for path in [
            "",
            "some.profile/",
            "some.profile/reels/",
            "explore/",
            "accounts/login/",
            "p/",
            "reels/audio/123",
            "reel/a%2Fb",
            "p/ABC/more",
            "p/ABC/embed/more",
            "p/ABC/extra/embed",
            "share/",
            "share/reel/",
            "share/ABC/embed/",
            "share/reel/ABC/embed/captioned/",
            "stories/reel/ABC",
            "share/stories/ABC",
            "direct/p/ABC",
        ] {
            let parsed = parse_url(&format!("https://www.instagram.com/{path}")).unwrap();
            assert!(!parsed.content_type.is_supported(), "{path}");
            assert_eq!(parsed.content_id, None, "{path}");
        }
    }

    #[test]
    fn video_inside_a_list_is_offered_as_a_list_on_both_hosts() {
        let list = parse_url("https://www.youtube.com/watch?list=PL1").unwrap();
        assert_eq!(list.content_id.as_deref(), Some("PL1"));
        assert_eq!(list.content_type, ParsedContentType::Playlist);
        assert_eq!(
            kind("https://www.youtube.com/watch?v=abc&list="),
            ParsedContentType::Video
        );
        assert!(matches!(
            kind("https://www.youtube.com/watch?v=abc&list=RDabc"),
            ParsedContentType::Playlist
        ));
        assert!(matches!(
            kind("https://youtu.be/abc?list=PL1"),
            ParsedContentType::Playlist
        ));
        assert!(matches!(
            kind("https://youtu.be/abc"),
            ParsedContentType::Video
        ));
    }
}
