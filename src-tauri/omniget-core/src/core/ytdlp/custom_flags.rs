fn option_values(arg: &str) -> usize {
    // WHY: yt-dlp accepts option-like filenames, including a literal "--no-warnings".
    const SINGLE: &str = "
        update-to use-extractors ies default-search config-locations plugin-dirs js-runtimes
        remote-components wait-for-video color compat-options preset-alias proxy socket-timeout
        source-address impersonate geo-verification-proxy xff geo-bypass-country geo-bypass-ip-block
        playlist-start playlist-end playlist-items match-title reject-title min-filesize max-filesize
        date datebefore dateafter min-views max-views match-filters break-match-filters age-limit
        download-archive max-downloads skip-playlist-after-errors username password twofactor
        netrc-location netrc-cmd video-password ap-mso ap-username ap-password client-certificate
        client-certificate-key client-certificate-password format format-sort merge-output-format
        sub-format sub-langs srt-langs concurrent-fragments limit-rate rate-limit throttled-rate
        retries file-access-retries fragment-retries retry-sleep buffer-size http-chunk-size
        download-sections downloader external-downloader downloader-args external-downloader-args
        encoding user-agent referer add-headers sleep-requests sleep-interval min-sleep-interval
        max-sleep-interval sleep-subtitles print progress-template progress-delta batch-file paths
        output output-na-placeholder autonumber-size autonumber-start trim-filenames trim-file-names
        load-info-json cookies cookies-from-browser cache-dir audio-format audio-quality remux-video
        recode-video postprocessor-args ppa metadata-from-title parse-metadata concat-playlist fixup
        ffmpeg-location exec exec-before-download convert-subs convert-sub convert-subtitles
        convert-thumbnails remove-chapters use-postprocessor sponsorblock-mark sponsorblock-remove
        sponsorblock-chapter-title sponsorblock-api extractor-retries extractor-args sponskrub-location
        sponskrub-args cn-verification-proxy";
    if let Some(long) = arg.strip_prefix("--") {
        let (name, attached) = long
            .split_once('=')
            .map_or((long, 0), |(name, _)| (name, 1));
        let count = match name {
            "update" | "geo-bypass" | "netrc" | "progress" | "sponskrub" => 0,
            "print" => 1,
            _ if "print-to-file".starts_with(name) || "alias".starts_with(name) => 2,
            _ if "replace-in-metadata".starts_with(name) => 3,
            _ => usize::from(
                SINGLE
                    .split_ascii_whitespace()
                    .any(|opt| opt.starts_with(name)),
            ),
        };
        return count.saturating_sub(attached);
    }
    if let Some(short) = arg.strip_prefix('-') {
        if let Some(index) = short.bytes().position(|c| b"tIup2fSNrROaPo".contains(&c)) {
            return usize::from(index + 1 == short.len());
        }
    }
    0
}

pub(super) fn keep_download_warnings(args: &mut Vec<String>) -> usize {
    // WHY: Older saved commands hide the only sign that yt-dlp left the tracks unmerged.
    if !args
        .iter()
        .any(|arg| matches!(arg.as_str(), "--no-warnings" | "--"))
    {
        return args.len();
    }
    let mut i = 0;
    while let Some(arg) = args.get(i) {
        match arg.as_str() {
            "--" => return i,
            "--no-warnings" => {
                args.remove(i);
            }
            _ => i += 1 + option_values(arg),
        }
    }
    args.len()
}

pub fn validate_custom_flags(args: &[String]) -> Result<(), &'static str> {
    const BLOCKED: &[&str] = &[
        "exec",
        "exec-before-download",
        "alias",
        "config-locations",
        "plugin-dirs",
        "use-postprocessor",
        "netrc-cmd",
        "ffmpeg-location",
        "downloader",
        "downloader-args",
        "external-downloader",
        "external-downloader-args",
        "js-runtimes",
        "batch-file",
    ];
    for arg in args {
        let blocked = arg.strip_prefix("--").is_some_and(|option| {
            let name = option.split('=').next().unwrap_or_default();
            !name.is_empty() && BLOCKED.iter().any(|flag| flag.starts_with(name))
        });
        if arg.starts_with("-a") || blocked {
            return Err("Custom commands, plugins and external configuration are disabled in download options.");
        }
    }
    Ok(())
}

pub fn retry_args(args: Vec<String>) -> Result<Vec<String>, &'static str> {
    let mut kept = Vec::with_capacity(args.len());
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let key = arg.split('=').next().unwrap_or_default();
        if matches!(
            key,
            "--ffmpeg-location" | "--js-runtimes" | "--downloader" | "--downloader-args"
        ) {
            if !arg.contains('=') {
                iter.next().ok_or("Missing download option value.")?;
            }
        } else {
            kept.push(arg);
        }
    }
    validate_custom_flags(&kept)?;
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_options_remain_available() {
        let args = [
            "-f",
            "bv*+ba/b",
            "--merge-output-format",
            "mp4",
            "--embed-subs",
            "--skip-download",
            "--write-thumbnail",
            "--convert-thumbnails",
            "jpg",
            "--ignore-config",
            "--extract-audio",
            "--no-exec",
            "--",
            "https://example.org",
        ];
        assert!(validate_custom_flags(&args.map(String::from)).is_ok());
    }

    #[test]
    fn edited_commands_drop_managed_programs_before_validation() {
        let original = [
            "yt-dlp",
            "--ffmpeg-location",
            "/opt/ffmpeg",
            "--js-runtimes=node",
            "--downloader",
            "https:aria2c",
            "--downloader-args",
            "aria2c:-x 8",
            "-f",
            "best",
        ];
        let retry = retry_args(original.map(String::from).to_vec()).unwrap();
        assert_eq!(retry, ["yt-dlp", "-f", "best"]);
        assert!(retry_args(vec!["--exec".into(), "command".into()]).is_err());
    }

    #[test]
    fn command_hooks_and_indirect_options_are_rejected() {
        for flag in [
            "--exec",
            "--exec-before-download",
            "--exec=",
            "--exe",
            "--alias",
            "--config-locations",
            "--plugin-dirs",
            "--netrc-cmd=command",
            "--external-downloader",
            "--downloader-args",
            "--ffmpeg-location",
            "--js-runtime",
            "--batch-file",
            "-a",
            "-afile",
            "--use-postprocessor",
        ] {
            assert!(
                validate_custom_flags(&[flag.to_string()]).is_err(),
                "{flag}"
            );
        }
    }
}
