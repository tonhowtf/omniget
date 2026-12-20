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
