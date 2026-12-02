pub mod arxiv;
pub mod bilibili;
pub mod bluesky;
pub mod cookie_provider;
pub mod direct_file;
pub mod douyin;
pub mod ftp;
pub mod generic_ytdlp;
pub mod github_release;
pub mod huggingface;
pub mod instagram;
pub mod p2p;
pub mod p2p_words;
pub mod pinterest;
pub mod reddit;
pub mod threads;
pub mod tiktok;
pub mod traits;
pub mod twitch;
pub mod twitter;
pub mod vimeo;
pub mod youtube;

pub use arxiv::ArxivDownloader;
pub use bilibili::BilibiliDownloader;
pub use bluesky::BlueskyDownloader;
pub use direct_file::DirectFileDownloader;
pub use douyin::DouyinDownloader;
pub use ftp::FtpDownloader;
pub use generic_ytdlp::GenericYtdlpDownloader;
pub use github_release::GitHubReleaseDownloader;
pub use huggingface::HuggingFaceDownloader;
pub use instagram::InstagramDownloader;
pub use p2p::P2pDownloader;
pub use pinterest::PinterestDownloader;
pub use reddit::RedditDownloader;
pub use threads::ThreadsDownloader;
pub use tiktok::TikTokDownloader;
pub use traits::PlatformDownloader;
pub use twitch::TwitchClipsDownloader;
pub use twitter::TwitterDownloader;
pub use vimeo::VimeoDownloader;
pub use youtube::YouTubeDownloader;

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

const DIRECT_FILE_EXTENSIONS: &[&str] = &[
    "zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "zst", "exe", "msi", "dmg", "pkg", "deb",
    "rpm", "appimage", "apk", "iso", "pdf", "epub", "kepub", "mobi", "azw3", "fb2", "fbz", "cbz",
    "cbr", "cb7", "cbt", "djvu", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp",
    "rtf", "txt", "csv", "jpg", "jpeg", "png", "gif", "webp", "bmp", "tiff", "svg", "heic", "avif",
    "bin", "dat", "img", "jar", "whl", "cab", "tbz", "lz4",
];

pub fn is_direct_file_url(url_str: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url_str) else {
        return false;
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return false;
    }
    let path = parsed.path().to_lowercase();
    let Some(last) = path.rsplit('/').next() else {
        return false;
    };
    let Some((name, ext)) = last.rsplit_once('.') else {
        return false;
    };
    !name.is_empty() && DIRECT_FILE_EXTENSIONS.contains(&ext)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    YouTube,
    Instagram,
    Threads,
    TikTok,
    Twitter,
    Reddit,
    Twitch,
    Pinterest,
    Bluesky,
    Telegram,
    Vimeo,
    Bilibili,
    Other(String),
}

impl fmt::Display for Platform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Platform::YouTube => "youtube",
            Platform::Instagram => "instagram",
            Platform::Threads => "threads",
            Platform::TikTok => "tiktok",
            Platform::Twitter => "twitter",
            Platform::Reddit => "reddit",
            Platform::Twitch => "twitch",
            Platform::Pinterest => "pinterest",
            Platform::Bluesky => "bluesky",
            Platform::Telegram => "telegram",
            Platform::Vimeo => "vimeo",
            Platform::Bilibili => "bilibili",
            Platform::Other(ref name) => name.as_str(),
        };
        write!(f, "{}", name)
    }
}

impl FromStr for Platform {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "youtube" | "yt" => Ok(Platform::YouTube),
            "instagram" | "ig" => Ok(Platform::Instagram),
            "threads" => Ok(Platform::Threads),
            "tiktok" | "tt" => Ok(Platform::TikTok),
            "twitter" | "x" => Ok(Platform::Twitter),
            "reddit" => Ok(Platform::Reddit),
            "twitch" => Ok(Platform::Twitch),
            "pinterest" => Ok(Platform::Pinterest),
            "bluesky" | "bsky" => Ok(Platform::Bluesky),
            "telegram" | "tg" => Ok(Platform::Telegram),
            "vimeo" => Ok(Platform::Vimeo),
            "bilibili" | "b站" => Ok(Platform::Bilibili),
            _ => Err(format!("Unknown platform: {}", s)),
        }
    }
}

impl Platform {
    pub fn from_url(url_str: &str) -> Option<Self> {
        if url_str.starts_with("p2p:") {
            return Some(Platform::Other("p2p".to_string()));
        }

        if url_str.starts_with("magnet:")
            || url_str.ends_with(".torrent")
            || is_bare_info_hash(url_str)
        {
            return Some(Platform::Other("magnet".to_string()));
        }

        if arxiv::parse_arxiv_url(url_str).is_some() {
            return Some(Platform::Other("arxiv".to_string()));
        }

        if huggingface::parse_huggingface_url(url_str).is_some_and(|r| r.file_path.is_some()) {
            return Some(Platform::Other("huggingface".to_string()));
        }

        if github_release::is_github_download_url(url_str) {
            return Some(Platform::Other("github".to_string()));
        }

        let parsed = url::Url::parse(url_str).ok()?;
        let host = parsed.host_str()?.to_lowercase();

        let matches =
            |domain: &str| -> bool { host == domain || host.ends_with(&format!(".{}", domain)) };

        if matches("youtube.com") || matches("youtube-nocookie.com") || host == "youtu.be" {
            Some(Platform::YouTube)
        } else if matches("instagram.com") || matches("ddinstagram.com") {
            Some(Platform::Instagram)
        } else if matches("threads.net") || matches("threads.com") {
            Some(Platform::Threads)
        } else if matches("tiktok.com") {
            Some(Platform::TikTok)
        } else if matches("twitter.com")
            || matches("x.com")
            || matches("vxtwitter.com")
            || matches("fixvx.com")
        {
            Some(Platform::Twitter)
        } else if matches("reddit.com") || host == "v.redd.it" || host == "redd.it" {
            Some(Platform::Reddit)
        } else if matches("twitch.tv") {
            Some(Platform::Twitch)
        } else if host == "pin.it" || host.contains("pinterest.") {
            Some(Platform::Pinterest)
        } else if host == "bsky.app" || host.ends_with(".bsky.app") {
            Some(Platform::Bluesky)
        } else if host == "t.me" || matches("telegram.me") || matches("telegram.org") {
            Some(Platform::Telegram)
        } else if matches("vimeo.com") {
            Some(Platform::Vimeo)
        } else if matches("bilibili.com") || matches("bilibili.tv") || host == "b23.tv" {
            Some(Platform::Bilibili)
        } else if matches("douyin.com") || matches("iesdouyin.com") || matches("amemv.com") {
            Some(Platform::Other("douyin".to_string()))
        } else if matches("kuaishou.com") {
            Some(Platform::Other("kuaishou".to_string()))
        } else if matches("xiaohongshu.com") || matches("xhslink.com") {
            Some(Platform::Other("xiaohongshu".to_string()))
        } else if matches("v.qq.com") || (matches("qq.com") && parsed.path().starts_with("/x/")) {
            Some(Platform::Other("tencentvideo".to_string()))
        } else if matches("iqiyi.com") {
            Some(Platform::Other("iqiyi".to_string()))
        } else if matches("mgtv.com") {
            Some(Platform::Other("mgtv".to_string()))
        } else if matches("youku.com") {
            Some(Platform::Other("youku".to_string()))
        } else if is_direct_file_url(url_str) {
            Some(Platform::Other("direct_file".to_string()))
        } else {
            None
        }
    }
}

pub fn is_bare_info_hash(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.len() == 40 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return true;
    }
    if trimmed.len() == 32
        && trimmed
            .bytes()
            .all(|b| matches!(b, b'A'..=b'Z' | b'a'..=b'z' | b'2'..=b'7'))
    {
        return true;
    }
    false
}
