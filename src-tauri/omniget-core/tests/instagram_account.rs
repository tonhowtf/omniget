#![cfg(unix)]

use omniget_core::core::{log_hook, ytdlp};
use omniget_core::platforms::{InstagramDownloader, PlatformDownloader};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, SystemTime};

#[tokio::test]
async fn instagram_metadata_uses_only_the_selected_account_for_each_request() {
    let dir = tempfile::tempdir().unwrap();
    let extractor = dir.path().join("fixture-extractor");
    fs::write(
        &extractor,
        r#"#!/bin/sh
set -eu
while [ "$#" -gt 0 ]; do
    if [ "$1" = "--cookies" ]; then
        IFS= read -r account < "$2"
        case "$account" in
            first|first-session|second) ;;
            *) exit 2 ;;
        esac
        echo updated > "$2"
        printf '{"id":"%s"}\n' "$account"
        exit 0
    fi
    shift
done
exit 3
"#,
    )
    .unwrap();
    fs::set_permissions(&extractor, fs::Permissions::from_mode(0o700)).unwrap();
    let accounts = ["first", "first-session", "second", "expired"];
    for slug in accounts {
        fs::write(dir.path().join(format!("{slug}.txt")), format!("{slug}\n")).unwrap();
    }
    fs::File::options()
        .write(true)
        .open(dir.path().join("expired.txt"))
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(30 * 86400))
        .unwrap();

    let post = "https://www.instagram.com/p/ABC/";
    let root = dir.path().to_owned();
    ytdlp::set_per_domain_cookie_fn(move |url| {
        assert_eq!(url, post);
        let slug = log_hook::current_cookie_slug()?;
        Some(root.join(format!("{slug}.txt")))
    });
    ytdlp::set_global_cookie_file_fn(|| panic!("another account must not be substituted"));
    let native = InstagramDownloader::new();
    for slug in ["missing", "expired"] {
        let result = log_hook::CURRENT_COOKIE_SLUG
            .scope(Some(slug.into()), native.get_media_info(post))
            .await;
        assert!(result.err().unwrap().to_string().contains("requires login"));
    }
    for slug in [
        "first",
        "first-session",
        "second",
        "missing",
        "expired",
        "first",
    ] {
        let result = log_hook::CURRENT_COOKIE_SLUG
            .scope(
                Some(slug.into()),
                ytdlp::get_video_info(&extractor, post, &[]),
            )
            .await;
        match slug {
            "missing" | "expired" => {
                let message = result.unwrap_err().to_string();
                assert!(message.contains("requires login"));
                assert!(!message.contains(dir.path().to_str().unwrap()));
            }
            _ => assert_eq!(result.unwrap()["id"], slug),
        }
        assert!(log_hook::current_cookie_slug().is_none());
        for original in accounts {
            assert_eq!(
                fs::read_to_string(dir.path().join(format!("{original}.txt"))).unwrap(),
                format!("{original}\n")
            );
        }
    }
}
