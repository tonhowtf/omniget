pub fn full_chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(e) = cause {
        let part = e.to_string();
        if !text.contains(&part) {
            text.push_str(": ");
            text.push_str(&part);
        }
        cause = e.source();
    }
    text
}

pub fn is_terminal_category(category: &str) -> bool {
    matches!(
        category,
        "not_found"
            | "broken_source"
            | "postprocess_failed"
            | "restricted"
            | "auth_required"
            | "access_denied"
            | "invalid_output"
            | "folder_permission"
    )
}

fn http_status(lower: &str) -> Option<u16> {
    for marker in [
        "http error ",
        "http/1.1 ",
        "http/2 ",
        "http ",
        "status code ",
        "status ",
    ] {
        let mut rest = lower;
        while let Some(at) = rest.find(marker) {
            let after = &rest[at + marker.len()..];
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.len() == 3 {
                if let Ok(code) = digits.parse::<u16>() {
                    if (100..600).contains(&code) {
                        return Some(code);
                    }
                }
            }
            rest = &rest[at + marker.len()..];
        }
    }
    None
}

fn is_age_statement(lower: &str) -> bool {
    [
        "age-restricted",
        "age restricted",
        "age-gated",
        "age gate",
        "age verification",
        "verify your age",
        "confirm your age",
        "inappropriate for some users",
        "adult content",
        "nsfw",
    ]
    .iter()
    .any(|p| lower.contains(p))
}

pub fn is_egress_failure(lower: &str) -> bool {
    [
        "unable to connect to proxy",
        "tunnel connection failed",
        "proxyerror",
        "proxy error",
        "certificate verify failed",
        "certificate_verify_failed",
        "bad certificate",
        "invalid peer certificate",
        "name resolution",
        "failed to lookup address",
        "nodename nor servname",
        "name or service not known",
        "getaddrinfo failed",
        "connect timeout",
        "egress failed",
    ]
    .iter()
    .any(|p| lower.contains(p))
        || (lower.contains("(connect)") && lower.contains("timed out"))
}

fn without_urls(lower: &str) -> String {
    let mut out = String::with_capacity(lower.len());
    let mut rest = lower;
    loop {
        let at = [rest.find("http://"), rest.find("https://")]
            .into_iter()
            .flatten()
            .min();
        let Some(at) = at else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..at]);
        out.push_str("<url>");
        let tail = &rest[at..];
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')' | '('))
            .unwrap_or(tail.len());
        rest = &tail[end..];
    }
}

pub fn classify_download_error(error: &str) -> (&str, &str) {
    let lower = without_urls(&error.to_lowercase());
    let status = http_status(&lower);

    if lower.starts_with("post-processing failed at the ") {
        return (
            "postprocess_failed",
            "A step after the download failed. The message names it.",
        );
    }

    if is_egress_failure(&lower) {
        return (
            "egress_failed",
            "Network egress failed (proxy, TLS or DNS) before the platform answered. Retry; check the connection if it persists.",
        );
    }

    if lower.contains("ip address is blocked")
        || lower.contains("your ip is blocked")
        || lower.contains("blocked from accessing")
        || lower.contains("ip has been blocked")
        || lower.contains("platform blocked access")
    {
        return (
            "blocked_by_platform",
            "The platform blocked access to this content from this network.",
        );
    }

    if status.is_some_and(|s| (500..600).contains(&s))
        || lower.contains("service unavailable")
        || lower.contains("bad gateway")
        || lower.contains("gateway timeout")
        || lower.contains("gateway time-out")
        || lower.contains("internal server error")
    {
        return (
            "server_error",
            "The server had a temporary error (service unavailable). Try again later.",
        );
    }

    if lower.contains("yt-dlp --version timed out") {
        return (
            "ytdlp_slow",
            "yt-dlp is installed but took too long to answer. The computer may be busy; try again.",
        );
    }
    let ytdlp_did_not_open = [
        "failed to start yt-dlp",
        "failed to spawn yt-dlp",
        "yt-dlp not found",
        "yt-dlp is not installed",
        "yt-dlp not installed",
        "yt-dlp is required",
        "yt-dlp unavailable",
        "could not find yt-dlp",
        "no downloader",
    ]
    .iter()
    .any(|m| lower.contains(m));
    if ytdlp_did_not_open {
        return (
            "ytdlp_needed",
            "yt-dlp is required. Install it from Settings.",
        );
    }
    if lower.contains("ffmpeg not found") || lower.contains("ffprobe not found") {
        return (
            "ffmpeg_needed",
            "FFmpeg is required for this download. Install it from Settings.",
        );
    }

    if (lower.contains("unable to download video data")
        || lower.contains("refused part of the download"))
        && (lower.contains("403") || lower.contains("forbidden"))
    {
        return (
            "rate_limited",
            "The site refused the media download midway (HTTP 403). It is usually temporary: retry in a moment.",
        );
    }

    if lower.contains("fragment") && (lower.contains("not found") || lower.contains("404"))
        || lower.contains("downloaded file is empty")
        || lower.contains("conflicting range")
        || lower.contains("unable to download video data")
        || lower.contains("no video formats found")
    {
        return (
            "broken_source",
            "The source served incomplete or missing media (fragments not found). The content is probably gone.",
        );
    }

    if lower.contains("conversion failed")
        || lower.contains("postprocessing:") && lower.contains("error")
    {
        return (
            "postprocess_failed",
            "Post-processing failed: the downloaded streams are incomplete or unsupported.",
        );
    }

    if lower.contains("returned html instead of media") {
        return ("invalid_output", "The server returned a page instead of media. Authentication or an expired link is possible, but not confirmed.");
    }
    if (lower.contains("403") || lower.contains("forbidden"))
        && !["login required", "sign in", "authentication required"]
            .iter()
            .any(|s| lower.contains(s))
    {
        return ("access_denied", "Access was denied. A 403 alone does not identify whether authentication, rate limits, an expired URL or another restriction caused it.");
    }
    if status == Some(401)
        || lower.contains("unauthorized")
        || lower.contains("unauthorised")
        || lower.contains("cookie")
        || lower.contains("login")
        || lower.contains("log in")
        || lower.contains("logged in")
        || lower.contains("registered users")
        || lower.contains("sign in")
        || lower.contains("authentication")
    {
        return ("auth_required", "This content requires login. Install the browser extension and visit the site while logged in.");
    }

    if lower.contains("captcha")
        || lower.contains("blocking")
        || lower.contains("rate limit")
        || lower.contains("429")
        || lower.contains("too many")
    {
        return (
            "rate_limited",
            "Too many requests. Try again in a few minutes.",
        );
    }

    if lower.contains("private") || lower.contains("restricted") || is_age_statement(&lower) {
        return ("restricted", "This content is private or age-restricted.");
    }

    if lower.contains("downloaded file") && lower.contains("not found") {
        return (
            "file_missing",
            "Downloaded file could not be located in the output folder.",
        );
    }

    if lower.contains("not found")
        || lower.contains("404")
        || lower.contains("unavailable")
        || lower.contains("deleted")
    {
        return ("not_found", "Content not found or has been deleted.");
    }

    if lower.contains("requested format is not available") {
        return (
            "format_unavailable",
            "No format of this media fits the requested options.",
        );
    }
    if lower.contains("protected by a password") || lower.contains("--video-password") {
        return ("auth_required", "This content is password-protected.");
    }
    if lower.contains("empty media response") {
        return (
            "auth_required",
            "The platform returned no media without a login.",
        );
    }
    if lower.contains("unable to extract")
        || lower.contains("failed to parse json")
        || lower.contains("please report this issue")
        || lower.contains("extractor is broken")
    {
        return (
            "extractor_failure",
            "The extractor could not read this page; the site may have changed. Updating yt-dlp may help, but that is not confirmed.",
        );
    }

    if lower.contains("ffmpeg") || lower.contains("mux") || lower.contains("merge") {
        return (
            "ffmpeg_needed",
            "FFmpeg is required for this download. Install it from Settings.",
        );
    }

    let no_permission = [
        "permission denied",
        "access is denied",
        "(os error 5)",
        "(os error 13)",
        "read-only file system",
    ]
    .iter()
    .any(|m| lower.contains(m));
    if no_permission && !lower.contains("cookie") {
        return (
            "folder_permission",
            "OmniGet is not allowed to write in this folder. Choose another download folder or change its permissions.",
        );
    }

    if lower.contains("nsig") || lower.contains("signature") || lower.contains("cipher") {
        return (
            "ytdlp_outdated",
            "yt-dlp needs updating. Restart the app to auto-update.",
        );
    }

    if lower.contains("preview only")
        || lower.contains("only a preview")
        || lower.contains("members-only")
        || lower.contains("join this channel")
    {
        return (
            "auth_required",
            "This video only offers a preview without signing in.",
        );
    }

    if lower.contains("is live") || lower.contains("live event will begin") {
        return (
            "live_stream",
            "This link is a live stream. Use Live Record to capture it.",
        );
    }

    ("unknown", error)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorAction {
    SignIn,
    Verify,
    RecordLive,
    UseExtension,
    CheckProxy,
    Retry,
    RepairTools,
    None,
}

pub fn classify_download_error_action(error: &str) -> (&str, &str, ErrorAction) {
    let (cat, msg) = classify_download_error(error);
    let action = match cat {
        "auth_required" => ErrorAction::SignIn,
        "captcha_required" | "bot_check" => ErrorAction::Verify,
        "live_stream" => ErrorAction::RecordLive,
        "extractor_failure" | "unsupported_url" | "format_unavailable" => ErrorAction::UseExtension,
        "egress_failed" | "geo_blocked" | "access_denied" => ErrorAction::CheckProxy,
        "rate_limited" | "network" | "timeout" => ErrorAction::Retry,
        "ffmpeg_needed" | "ytdlp_needed" | "ytdlp_outdated" => ErrorAction::RepairTools,
        _ => ErrorAction::None,
    };
    (cat, msg, action)
}

#[cfg(test)]
mod tests {
    use super::classify_download_error;

    #[test]
    fn a_folder_without_permission_is_not_a_missing_engine() {
        for message in [
            "yt-dlp: ERROR: unable to open for writing: [Errno 13] Permission denied: '/Volumes/Disk/Clip.mp4.part'",
            "Permission denied (os error 13)",
            "Access is denied. (os error 5)",
        ] {
            assert_eq!(classify_download_error(message).0, "folder_permission", "{message}");
        }
    }

    #[test]
    fn an_engine_that_did_not_open_is_still_missing() {
        for message in [
            "Failed to start yt-dlp: No such file or directory (os error 2)",
            "Failed to start yt-dlp: Permission denied (os error 13)",
            "yt-dlp not found",
            "yt-dlp unavailable: no space left on device",
        ] {
            assert_eq!(
                classify_download_error(message).0,
                "ytdlp_needed",
                "{message}"
            );
        }
    }

    #[test]
    fn a_missing_ffmpeg_is_not_missing_content() {
        for message in [
            "FFmpeg not found. Install FFmpeg to download this format.",
            "ffprobe not found. FFmpeg is made of two programs and this one is missing. Install both in Settings.",
        ] {
            assert_eq!(classify_download_error(message).0, "ffmpeg_needed", "{message}");
        }
    }

    #[test]
    fn an_engine_that_was_slow_is_not_missing() {
        assert_eq!(
            classify_download_error("yt-dlp unavailable: yt-dlp --version timed out").0,
            "ytdlp_slow"
        );
    }
}
