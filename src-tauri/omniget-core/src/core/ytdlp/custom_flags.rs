pub fn validate_custom_flags(args: &[String]) -> Result<(), &'static str> {
    const BLOCKED: &[&str] = &[
        "exec",
        "exec-before-download",
        "alias",
        "config-locations",
        "plugin-dirs",
        "use-postprocessor",
    ];
    for arg in args {
        let Some(option) = arg.strip_prefix("--") else {
            continue;
        };
        let name = option.split('=').next().unwrap_or_default();
        if !name.is_empty() && BLOCKED.iter().any(|flag| flag.starts_with(name)) {
            return Err("Custom commands, plugins and external configuration are disabled in download options.");
        }
    }
    Ok(())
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
    fn command_hooks_and_indirect_options_are_rejected() {
        for flag in [
            "--exec",
            "--exec-before-download",
            "--exec=",
            "--exe",
            "--alias",
            "--config-locations",
            "--plugin-dirs",
        ] {
            assert!(
                validate_custom_flags(&[flag.to_string()]).is_err(),
                "{flag}"
            );
        }
    }
}
