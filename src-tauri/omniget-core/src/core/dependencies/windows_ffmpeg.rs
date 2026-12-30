use std::fs::{self, File};
use std::future::Future;
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use anyhow::Context;

pub(super) const DIR_NAME: &str = "ffmpeg-shutter";

// Serialize concurrent in-process FFmpeg installations cleanly before acquiring
// the cross-process lock file, avoiding tokio blocking-pool starvation and OS
// file-lock quirks across platforms.
static INSTALL_MUTEX: LazyLock<tokio::sync::Mutex<()>> =
    LazyLock::new(|| tokio::sync::Mutex::new(()));

// Keep this version and hash together. The archive pins the exact signed
// executables and DLLs verified for the Windows Application Control fix (#468).
const ARCHIVE_URL: &str =
    "https://www.shutterencoder.com/old%20versions/Windows/Shutter%20Encoder%2020.5%20Windows%2064bits.zip";
const ARCHIVE_SHA256: &str = "7045294174b215d95e4877672d6a68d1d051afa42c0c853ee47ae1bc19fc7313";
const ARCHIVE_LIBRARY: &str = "Shutter Encoder/app/Library";
const RENAME_ATTEMPTS: u32 = 50;
const RENAME_PAUSE: Duration = Duration::from_millis(100);
const FFMPEG: &str = "ffmpeg.exe";
const FFPROBE: &str = "ffprobe.exe";
const FILES: [&str; 9] = [
    FFMPEG,
    FFPROBE,
    "avcodec-63.dll",
    "avdevice-63.dll",
    "avfilter-12.dll",
    "avformat-63.dll",
    "avutil-61.dll",
    "swresample-7.dll",
    "swscale-10.dll",
];

fn has_complete_bundle(target: &Path) -> bool {
    FILES.iter().all(|file| target.join(file).is_file())
}

async fn acquire_install_lock(lock_path: PathBuf) -> anyhow::Result<File> {
    crate::core::blocking::spawn_blocking(move || {
        let lock_file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .with_context(|| format!("Could not open {}", lock_path.display()))?;
        // Wait for any concurrent FFmpeg installation instead of failing immediately.
        lock_file
            .lock()
            .context("Could not lock the managed FFmpeg installation")?;
        Ok(lock_file)
    })
    .await?
}

pub(super) async fn install_into(bin_dir: &Path, force: bool) -> anyhow::Result<PathBuf> {
    install_into_with(bin_dir, force, |bin_dir, target, install_lock| async move {
        download_and_publish(&bin_dir, &target, install_lock).await
    })
    .await
}

async fn install_into_with<F, Fut>(
    bin_dir: &Path,
    force: bool,
    installer: F,
) -> anyhow::Result<PathBuf>
where
    F: FnOnce(PathBuf, PathBuf, Arc<File>) -> Fut,
    Fut: Future<Output = anyhow::Result<PathBuf>>,
{
    install_into_checked(
        bin_dir,
        force,
        |exe| async move { super::ffmpeg_bundle_version(&exe).await.is_some() },
        installer,
    )
    .await
}

async fn install_into_checked<F, Fut, Check>(
    bin_dir: &Path,
    force: bool,
    usable: impl FnOnce(PathBuf) -> Check,
    installer: F,
) -> anyhow::Result<PathBuf>
where
    F: FnOnce(PathBuf, PathBuf, Arc<File>) -> Fut,
    Fut: Future<Output = anyhow::Result<PathBuf>>,
    Check: Future<Output = bool>,
{
    tokio::fs::create_dir_all(bin_dir).await?;
    let _in_process = INSTALL_MUTEX.lock().await;
    let install_lock = Arc::new(acquire_install_lock(bin_dir.join(".ffmpeg-install.lock")).await?);

    let target = bin_dir.join(DIR_NAME);
    restore_interrupted_install(&target)?;

    let executable = target.join(FFMPEG);
    if !force && has_complete_bundle(&target) && usable(executable.clone()).await {
        tracing::debug!(
            path = %executable.display(),
            "Reusing managed Windows FFmpeg bundle after waiting for install lock"
        );
        return Ok(executable);
    }

    let result = installer(bin_dir.to_path_buf(), target, Arc::clone(&install_lock)).await;
    drop(install_lock);
    result
}

async fn download_and_publish(
    bin_dir: &Path,
    target: &Path,
    install_lock: Arc<File>,
) -> anyhow::Result<PathBuf> {
    let workspace = tempfile::Builder::new()
        .prefix(".ffmpeg-staging-")
        .tempdir_in(bin_dir)?;
    let archive_path = workspace.path().join("shutter-encoder.zip");
    let client = crate::core::tools::client()?;
    crate::core::tools::download_to(
        &client,
        ARCHIVE_URL,
        &archive_path,
        &crate::core::tools::noop_progress(),
        "ffmpeg",
    )
    .await
    .context("Could not download the Shutter Encoder FFmpeg package")?;

    let (workspace, install_lock) = crate::core::blocking::spawn_blocking(move || {
        stage_archive(&archive_path, &workspace.path().join(DIR_NAME))?;
        Ok::<_, anyhow::Error>((workspace, install_lock))
    })
    .await??;
    let staged = workspace.path().join(DIR_NAME);
    super::check_staged_binary(staged.join(FFMPEG), "-version").await?;
    super::check_staged_binary(staged.join(FFPROBE), "-version").await?;

    let target = target.to_path_buf();
    crate::core::blocking::spawn_blocking(move || {
        // WHY: Cancellation must not release the lock or remove staging during publication.
        let _resources = (workspace, install_lock);
        // WHY: Wait here, before the installed bundle is moved, so FFmpeg stays available.
        let ready = staged.with_extension("ready");
        rename_when_released(&staged, &ready, || std::thread::sleep(RENAME_PAUSE))
            .context("Could not install the staged FFmpeg bundle")?;
        publish_bundle(&ready, &target)?;
        let executable = target.join(FFMPEG);
        tracing::info!("FFmpeg installed to {}", executable.display());
        Ok(executable)
    })
    .await?
}

fn stage_archive(archive_path: &Path, target: &Path) -> anyhow::Result<()> {
    let mut archive = File::open(archive_path)?;
    let (actual, _) = crate::core::checksum::sha256_reader(&mut archive)?;
    archive.rewind()?;
    if actual != ARCHIVE_SHA256 {
        let mut header = [0; 64];
        let len = archive.read(&mut header)?;
        let prefix = String::from_utf8_lossy(&header[..len]).to_ascii_lowercase();
        if prefix.trim_start().starts_with("<!doctype html")
            || prefix.trim_start().starts_with("<html")
        {
            anyhow::bail!("The FFmpeg download returned a web page instead of the ZIP. Use Pick file from disk to select a trusted ffmpeg.exe with ffprobe.exe beside it.");
        }
        anyhow::bail!("Shutter Encoder FFmpeg archive SHA-256 mismatch (expected {ARCHIVE_SHA256}, got {actual})");
    }
    extract_bundle(archive, target)
}

fn extract_bundle(archive: impl Read + Seek, target: &Path) -> anyhow::Result<()> {
    let mut archive = zip::ZipArchive::new(archive).context("Invalid Shutter Encoder ZIP")?;
    fs::create_dir_all(target)?;
    for file in FILES {
        let member = format!("{ARCHIVE_LIBRARY}/{file}");
        let mut entry = archive
            .by_name(&member)
            .with_context(|| format!("Missing {file} from the Shutter Encoder FFmpeg package"))?;
        anyhow::ensure!(
            entry.is_file() && !entry.is_symlink(),
            "Expected a regular file at {member}"
        );
        let mut output = File::create(target.join(file))?;
        io::copy(&mut entry, &mut output)?;
    }
    Ok(())
}

fn restore_interrupted_install(target: &Path) -> anyhow::Result<()> {
    let previous = target.with_extension("previous");
    // A prior run may have stopped between the two renames.
    if !target.exists() && previous.exists() {
        fs::rename(&previous, target).context("Could not restore the previous FFmpeg bundle")?;
    }
    Ok(())
}

// WHY: Windows on Arm keeps x64 programs open for a moment after they ran, to translate them.
fn rename_when_released(from: &Path, to: &Path, mut wait: impl FnMut()) -> io::Result<()> {
    for _ in 1..RENAME_ATTEMPTS {
        match fs::rename(from, to) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => wait(),
            result => return result,
        }
    }
    fs::rename(from, to)
}

fn publish_bundle(staged: &Path, target: &Path) -> anyhow::Result<()> {
    let previous = target.with_extension("previous");
    let had_previous = target.exists();
    if had_previous {
        if previous.exists() {
            fs::remove_dir_all(&previous).context("Could not remove the old FFmpeg backup")?;
        }
        fs::rename(target, &previous)
            .context("Could not move the previous FFmpeg bundle. Finish any running media tasks and try again")?;
    }

    if let Err(error) = fs::rename(staged, target) {
        if had_previous {
            fs::rename(&previous, target).with_context(|| {
                format!("Could not restore the previous FFmpeg bundle after installation failed ({error})")
            })?;
        }
        return Err(error).context("Could not install the staged FFmpeg bundle");
    }

    if had_previous {
        if let Err(error) = fs::remove_dir_all(&previous) {
            tracing::warn!(path = %previous.display(), %error, "Could not remove the old FFmpeg backup");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn archive_with(files: &[&str]) -> Cursor<Vec<u8>> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("ffmpeg.exe", options).unwrap();
        writer.write_all(b"wrong path").unwrap();
        for file in files {
            writer
                .start_file(format!("{ARCHIVE_LIBRARY}/{file}"), options)
                .unwrap();
            writer.write_all(file.as_bytes()).unwrap();
        }
        writer.finish().unwrap()
    }

    #[test]
    fn a_shared_ffmpeg_zip_keeps_the_dll_next_to_the_executables() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(DIR_NAME);

        extract_bundle(archive_with(&FILES), &target).unwrap();

        assert_eq!(fs::read_dir(&target).unwrap().count(), FILES.len());
        for name in FILES {
            assert_eq!(fs::read(target.join(name)).unwrap(), name.as_bytes());
        }
    }

    #[test]
    fn an_archive_without_a_required_dll_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let files = &FILES[..FILES.len() - 1];

        let error = extract_bundle(archive_with(files), dir.path()).unwrap_err();

        assert!(error.to_string().contains("Missing swscale-10.dll"));
    }

    #[test]
    fn a_vendor_redirect_to_html_explains_how_to_recover_without_extracting() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("redirect.zip");
        let target = dir.path().join(DIR_NAME);
        fs::write(&archive, b"<!DOCTYPE html>\n<html lang=\"en-US\">").unwrap();

        let error = stage_archive(&archive, &target).unwrap_err().to_string();

        assert!(error.contains("web page"));
        assert!(error.contains("Pick file from disk"));
        assert!(!target.exists());
    }

    #[test]
    fn an_archive_with_the_wrong_hash_is_rejected_before_extraction() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("wrong.zip");
        let target = dir.path().join(DIR_NAME);
        fs::write(&archive, archive_with(&FILES).into_inner()).unwrap();

        let error = stage_archive(&archive, &target).unwrap_err();

        assert!(error.to_string().contains("SHA-256 mismatch"));
        assert!(!target.exists());
    }

    #[test]
    fn publication_replaces_the_bundle_as_a_directory() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join(DIR_NAME);
        let staged = dir.path().join("staged");
        fs::create_dir(&old).unwrap();
        fs::write(old.join("obsolete.dll"), b"old").unwrap();
        extract_bundle(archive_with(&FILES), &staged).unwrap();

        publish_bundle(&staged, &old).unwrap();

        assert_eq!(fs::read_dir(&old).unwrap().count(), FILES.len());
        assert!(!old.join("obsolete.dll").exists());
        assert!(!old.with_extension("previous").exists());
        assert!(!staged.exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_bundle_that_is_still_open_is_renamed_once_it_is_released() {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("staged");
        let target = dir.path().join(DIR_NAME);
        extract_bundle(archive_with(&FILES), &staged).unwrap();
        let mut open = Some(File::open(staged.join(FFMPEG)).unwrap());
        let mut waits = 0;

        rename_when_released(&staged, &target, || {
            waits += 1;
            open.take();
        })
        .unwrap();

        assert!(waits >= 1);
        assert!(has_complete_bundle(&target));
        assert!(!staged.exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_bundle_that_stays_open_is_reported_as_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("staged");
        extract_bundle(archive_with(&FILES), &staged).unwrap();
        let _open = File::open(staged.join(FFMPEG)).unwrap();

        let error = rename_when_released(&staged, &dir.path().join(DIR_NAME), || {}).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(has_complete_bundle(&staged));
    }

    #[test]
    fn failed_publication_restores_the_previous_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(DIR_NAME);
        fs::create_dir(&target).unwrap();
        fs::write(target.join(FFMPEG), b"working").unwrap();

        let result = publish_bundle(&dir.path().join("missing"), &target);

        assert!(result.is_err());
        assert_eq!(fs::read(target.join(FFMPEG)).unwrap(), b"working");
        assert!(!target.with_extension("previous").exists());
    }

    #[test]
    fn an_interrupted_install_restores_the_previous_bundle_before_downloading() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(DIR_NAME);
        let previous = target.with_extension("previous");
        fs::create_dir(&previous).unwrap();
        fs::write(previous.join(FFMPEG), b"working").unwrap();

        restore_interrupted_install(&target).unwrap();

        assert_eq!(fs::read(target.join(FFMPEG)).unwrap(), b"working");
        assert!(!previous.exists());
    }

    #[tokio::test]
    async fn concurrent_installs_serialize_and_reuse_the_completed_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let entered = Arc::new(tokio::sync::Notify::new());

        let bin_dir_1 = dir.path().to_path_buf();
        let calls_1 = Arc::clone(&calls);
        let active_1 = Arc::clone(&active);
        let max_active_1 = Arc::clone(&max_active);
        let entered_1 = Arc::clone(&entered);

        let first = install_into_with(
            &bin_dir_1,
            false,
            move |bin_dir, target, _lock| async move {
                calls_1.fetch_add(1, Ordering::SeqCst);
                let now = active_1.fetch_add(1, Ordering::SeqCst) + 1;
                max_active_1.fetch_max(now, Ordering::SeqCst);
                // Verify the cross-process lock file is held throughout the install.
                let probe = fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(bin_dir.join(".ffmpeg-install.lock"))
                    .unwrap();
                assert!(matches!(
                    probe.try_lock(),
                    Err(fs::TryLockError::WouldBlock)
                ));
                entered_1.notify_one();
                tokio::time::sleep(Duration::from_millis(60)).await;
                extract_bundle(archive_with(&FILES), &target)?;
                active_1.fetch_sub(1, Ordering::SeqCst);
                Ok(target.join(FFMPEG))
            },
        );

        let bin_dir_2 = dir.path().to_path_buf();
        let calls_2 = Arc::clone(&calls);
        let active_2 = Arc::clone(&active);
        let max_active_2 = Arc::clone(&max_active);
        let entered_2 = Arc::clone(&entered);

        let second = async move {
            entered_2.notified().await;
            install_into_checked(
                &bin_dir_2,
                false,
                |_| std::future::ready(true),
                move |_, target, _lock| async move {
                    calls_2.fetch_add(1, Ordering::SeqCst);
                    let now = active_2.fetch_add(1, Ordering::SeqCst) + 1;
                    max_active_2.fetch_max(now, Ordering::SeqCst);
                    extract_bundle(archive_with(&FILES), &target)?;
                    active_2.fetch_sub(1, Ordering::SeqCst);
                    Ok(target.join(FFMPEG))
                },
            )
            .await
        };

        let (res1, res2) = tokio::join!(first, second);
        let expected = dir.path().join(DIR_NAME).join(FFMPEG);

        assert_eq!(res1.unwrap(), expected);
        assert_eq!(res2.unwrap(), expected);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(max_active.load(Ordering::SeqCst), 1);
        assert!(has_complete_bundle(&dir.path().join(DIR_NAME)));
    }

    #[tokio::test]
    async fn forced_concurrent_installs_serialize_without_overlapping() {
        let dir = tempfile::tempdir().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let entered = Arc::new(tokio::sync::Notify::new());

        let bin_dir_1 = dir.path().to_path_buf();
        let calls_1 = Arc::clone(&calls);
        let active_1 = Arc::clone(&active);
        let max_active_1 = Arc::clone(&max_active);
        let entered_1 = Arc::clone(&entered);

        let first = install_into_with(&bin_dir_1, true, move |_, target, _lock| async move {
            calls_1.fetch_add(1, Ordering::SeqCst);
            let now = active_1.fetch_add(1, Ordering::SeqCst) + 1;
            max_active_1.fetch_max(now, Ordering::SeqCst);
            entered_1.notify_one();
            tokio::time::sleep(Duration::from_millis(60)).await;
            extract_bundle(archive_with(&FILES), &target)?;
            active_1.fetch_sub(1, Ordering::SeqCst);
            Ok(target.join(FFMPEG))
        });

        let bin_dir_2 = dir.path().to_path_buf();
        let calls_2 = Arc::clone(&calls);
        let active_2 = Arc::clone(&active);
        let max_active_2 = Arc::clone(&max_active);
        let entered_2 = Arc::clone(&entered);

        let second = async move {
            entered_2.notified().await;
            install_into_with(&bin_dir_2, true, move |_, target, _lock| async move {
                calls_2.fetch_add(1, Ordering::SeqCst);
                let now = active_2.fetch_add(1, Ordering::SeqCst) + 1;
                max_active_2.fetch_max(now, Ordering::SeqCst);
                extract_bundle(archive_with(&FILES), &target)?;
                active_2.fetch_sub(1, Ordering::SeqCst);
                Ok(target.join(FFMPEG))
            })
            .await
        };

        let (res1, res2) = tokio::join!(first, second);
        let expected = dir.path().join(DIR_NAME).join(FFMPEG);

        assert_eq!(res1.unwrap(), expected);
        assert_eq!(res2.unwrap(), expected);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(max_active.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn non_forced_install_repairs_a_complete_but_unusable_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(DIR_NAME);
        extract_bundle(archive_with(&FILES), &target).unwrap();
        assert!(has_complete_bundle(&target));

        let result = install_into_with(dir.path(), false, |_, target, _| async move {
            fs::write(target.join(FFMPEG), b"replaced")?;
            Ok(target.join(FFMPEG))
        })
        .await
        .unwrap();

        assert_eq!(fs::read(result).unwrap(), b"replaced");
    }

    #[tokio::test]
    async fn non_forced_install_reuses_restored_interrupted_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(DIR_NAME);
        let previous = target.with_extension("previous");
        extract_bundle(archive_with(&FILES), &previous).unwrap();

        let calls = Arc::new(AtomicUsize::new(0));
        let calls_inner = Arc::clone(&calls);

        let result = install_into_checked(
            dir.path(),
            false,
            |_| std::future::ready(true),
            move |_, _, _| async move {
                calls_inner.fetch_add(1, Ordering::SeqCst);
                anyhow::bail!("installer should not run when restored bundle is complete")
            },
        )
        .await
        .unwrap();

        assert_eq!(result, target.join(FFMPEG));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(has_complete_bundle(&target));
        assert!(!previous.exists());
    }

    #[test]
    #[ignore = "set OMNIGET_TEST_SHUTTER_ARCHIVE to the pinned release ZIP"]
    fn the_pinned_shutter_release_extracts_the_complete_bundle() {
        let archive = std::env::var_os("OMNIGET_TEST_SHUTTER_ARCHIVE").unwrap();
        let dir = tempfile::tempdir().unwrap();

        stage_archive(Path::new(&archive), dir.path()).unwrap();

        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), FILES.len());
        for file in FILES {
            let payload = fs::read(dir.path().join(file)).unwrap();
            assert!(payload.starts_with(b"MZ"), "{file}");
        }
    }
}
