use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};

const ABORT_AFTER_KNOWN: u32 = 20;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SyncedProfile {
    pub url: String,
    pub added_at: i64,
    #[serde(default)]
    pub last_sync_at: Option<i64>,
    #[serde(default)]
    pub last_new: usize,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub incomplete: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncResult {
    pub profile: SyncedProfile,
    pub new_files: usize,
    pub skipped: usize,
    pub first_sync: bool,
    pub stopped_early: bool,
}

fn store_dir() -> Result<PathBuf, String> {
    let dir = omniget_core::core::paths::app_data_dir()
        .ok_or("No app data folder")?
        .join("profile-sync");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn load(dir: &Path) -> Vec<SyncedProfile> {
    std::fs::read_to_string(dir.join("profiles.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save(dir: &Path, list: &[SyncedProfile]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("profiles.json"), json).map_err(|e| e.to_string())
}

pub fn normalize_url(url: &str) -> String {
    let u = url.trim();
    let u = u.split('#').next().unwrap_or(u);
    let u = u.split('?').next().unwrap_or(u);
    u.trim_end_matches('/').replacen("://www.", "://", 1)
}

pub fn archive_name(url: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in normalize_url(url).bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}.sqlite3")
}

pub fn sync_args(
    url: &str,
    output_dir: &str,
    archive: &Path,
    first: bool,
    cookies: Option<&Path>,
) -> Vec<String> {
    let mut a = vec![
        "--no-colors".to_string(),
        "-d".to_string(),
        output_dir.to_string(),
        "--download-archive".to_string(),
        archive.to_string_lossy().into_owned(),
    ];
    if !first {
        a.push("--abort".to_string());
        a.push(ABORT_AFTER_KNOWN.to_string());
    }
    super::gallery_grab::append_gallery_source(&mut a, url, cookies);
    a
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[tauri::command(root = "omniget_ipc")]
pub fn profile_sync_list() -> Result<Vec<SyncedProfile>, String> {
    Ok(load(&store_dir()?))
}

#[tauri::command(root = "omniget_ipc")]
pub fn profile_sync_add(url: String) -> Result<Vec<SyncedProfile>, String> {
    let url = url.trim().to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Paste a web address that starts with http:// or https://".to_string());
    }
    omniget_core::core::platform_optout::ensure_allowed(&url)?;
    let dir = store_dir()?;
    let mut list = load(&dir);
    let key = normalize_url(&url);
    if !list.iter().any(|p| normalize_url(&p.url) == key) {
        list.push(SyncedProfile {
            url,
            added_at: now(),
            last_sync_at: None,
            last_new: 0,
            total: 0,
            folder: None,
            incomplete: false,
        });
        save(&dir, &list)?;
    }
    Ok(list)
}

#[tauri::command(root = "omniget_ipc")]
pub fn profile_sync_remove(url: String) -> Result<Vec<SyncedProfile>, String> {
    let dir = store_dir()?;
    let key = normalize_url(&url);
    let mut list = load(&dir);
    list.retain(|p| normalize_url(&p.url) != key);
    let _ = std::fs::remove_file(dir.join(archive_name(&url)));
    save(&dir, &list)?;
    Ok(list)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn profile_sync_run(url: String, output_dir: String) -> Result<SyncResult, String> {
    if output_dir.trim().is_empty() {
        return Err("Choose a download folder first".to_string());
    }
    omniget_core::core::platform_optout::ensure_allowed(&url)?;
    std::fs::create_dir_all(&output_dir).map_err(|e| e.to_string())?;
    let dir = store_dir()?;
    let bin = omniget_core::core::dependencies::ensure_gallerydl()
        .await
        .ok_or_else(|| "gallery-dl is not available on this computer".to_string())?;

    let cookies = url::Url::parse(&url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .and_then(|host| omniget_core::platforms::cookie_provider::cookie_path_for(&host))
        .filter(|f| std::fs::metadata(f).map(|m| m.len() > 0).unwrap_or(false));
    sync_with(&dir, &bin, &url, &output_dir, cookies).await
}

fn update_profile(
    dir: &Path,
    url: &str,
    change: impl FnOnce(&mut SyncedProfile),
) -> Result<SyncedProfile, String> {
    let mut list = load(dir);
    let key = normalize_url(url);
    let at = match list.iter().position(|p| normalize_url(&p.url) == key) {
        Some(at) => at,
        None => {
            list.push(SyncedProfile {
                url: url.to_string(),
                added_at: now(),
                last_sync_at: None,
                last_new: 0,
                total: 0,
                folder: None,
                incomplete: false,
            });
            list.len() - 1
        }
    };
    change(&mut list[at]);
    let profile = list[at].clone();
    save(dir, &list)?;
    Ok(profile)
}

async fn sync_with(
    dir: &Path,
    bin: &Path,
    url: &str,
    output_dir: &str,
    cookies: Option<PathBuf>,
) -> Result<SyncResult, String> {
    let archive = dir.join(archive_name(url));
    let new_archive = !archive.exists();
    // WHY: Saved before the run, so closing the app halfway still leads to a full pass next time.
    let full_pass =
        update_profile(dir, url, |p| p.incomplete = p.incomplete || new_archive)?.incomplete;
    let output = omniget_core::core::process::command(bin)
        .args(sync_args(
            url,
            output_dir,
            &archive,
            full_pass,
            cookies.as_deref(),
        ))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Failed to start gallery-dl: {e}"))?;
    let mut child = output;
    let stdout = child.stdout.take().ok_or("No output from gallery-dl")?;
    let stderr = child.stderr.take().ok_or("No output from gallery-dl")?;
    let err_task = tokio::spawn(super::gallery_grab::last_gallery_error(stderr, cookies));
    let (mut saved, mut skipped, mut folder) = (0usize, 0usize, None::<String>);
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let line = line.trim();
        if line.is_empty() || line.starts_with('[') {
            continue;
        }
        if line.starts_with('#') {
            skipped += 1;
        } else {
            saved += 1;
            if folder.is_none() {
                folder = Path::new(line)
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned());
            }
        }
    }
    let status = child.wait().await.map_err(|e| e.to_string())?;
    let error = err_task.await.unwrap_or_default();
    if !status.success() && saved == 0 && skipped == 0 {
        return Err(error.unwrap_or_else(|| "gallery-dl could not read this profile".to_string()));
    }

    let finished = status.success();
    let profile = update_profile(dir, url, |entry| {
        entry.last_sync_at = Some(now());
        entry.last_new = saved;
        entry.total += saved;
        entry.incomplete = !finished && (entry.incomplete || saved > 0);
        if folder.is_some() {
            entry.folder = folder;
        }
    })?;
    Ok(SyncResult {
        profile,
        new_files: saved,
        skipped,
        first_sync: full_pass,
        stopped_early: !finished,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_places_cookie_options_before_the_only_url() {
        let url = "https://example.test/profile";
        let archive = Path::new("history.sqlite3");
        let cookies = Path::new("session files/example.txt");
        for first in [true, false] {
            for session in [None, Some(cookies)] {
                let args = sync_args(url, "media", archive, first, session);
                let mut expected = vec![
                    "--no-colors",
                    "-d",
                    "media",
                    "--download-archive",
                    "history.sqlite3",
                ];
                if !first {
                    expected.extend(["--abort", "20"]);
                }
                if session.is_some() {
                    expected.extend(["--cookies", "session files/example.txt"]);
                }
                expected.extend(["--", url]);
                assert_eq!(args, expected);
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_interrupted_first_sync_is_reported_and_reads_everything_next_time() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("gallery-dl");
        let fake = |body: &str| {
            std::fs::write(
                &bin,
                format!(
                    "#!/bin/sh\necho \"$*\" > '{}/args'\n{body}\n",
                    dir.path().display()
                ),
            )
            .unwrap();
            std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let args = || std::fs::read_to_string(dir.path().join("args")).unwrap();
        let url = "https://example.test/profile";
        let archive = dir.path().join(archive_name(url));

        fake("printf '/m/a.jpg\n/m/b.jpg\n/m/c.jpg\n'; exit 4");
        let first = sync_with(dir.path(), &bin, url, "/m", None).await.unwrap();
        std::fs::write(&archive, b"x").unwrap();
        assert_eq!((first.new_files, first.stopped_early), (3, true));
        assert!(first.profile.incomplete);

        fake("printf '# /m/a.jpg\n/m/old.jpg\n'");
        let second = sync_with(dir.path(), &bin, url, "/m", None).await.unwrap();
        assert!(!args().contains("--abort"));
        assert_eq!((second.new_files, second.stopped_early), (1, false));
        assert!(!second.profile.incomplete);
        assert_eq!(second.profile.total, 4);

        fake("printf '# /m/a.jpg\n'");
        sync_with(dir.path(), &bin, url, "/m", None).await.unwrap();
        assert!(args().contains("--abort 20"));

        fake("printf '/m/new.jpg\n'; exit 4");
        let broken = sync_with(dir.path(), &bin, url, "/m", None).await.unwrap();
        assert!(broken.stopped_early && broken.profile.incomplete);
    }
}
