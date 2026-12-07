use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};

use anyhow::Context;
use sha2::{Digest, Sha256};

pub(super) const DIR_NAME: &str = "ffmpeg-shutter";

// Keep this version and hash together. The archive pins the exact signed
// executables and DLLs verified for the Windows Application Control fix (#468).
const ARCHIVE_URL: &str =
    "https://www.shutterencoder.com/Shutter%20Encoder%2020.5%20Windows%2064bits.zip";
const ARCHIVE_SHA256: &str = "7045294174b215d95e4877672d6a68d1d051afa42c0c853ee47ae1bc19fc7313";
const ARCHIVE_LIBRARY: &str = "Shutter Encoder/app/Library";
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

pub(super) async fn install_into(bin_dir: &Path) -> anyhow::Result<PathBuf> {
    tokio::fs::create_dir_all(bin_dir).await?;
    let install_lock = tokio::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(bin_dir.join(".ffmpeg-install.lock"))
        .await?
        .into_std()
        .await;
    match install_lock.try_lock() {
        Ok(()) => {}
        Err(fs::TryLockError::WouldBlock) => {
            anyhow::bail!("Another FFmpeg installation is in progress");
        }
        Err(error) => return Err(error).context("Could not lock the managed FFmpeg installation"),
    }

    let target = bin_dir.join(DIR_NAME);
    restore_interrupted_install(&target)?;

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

    crate::core::blocking::spawn_blocking(move || {
        let _install_lock = install_lock;
        let staged = workspace.path().join(DIR_NAME);
        stage_archive(&archive_path, &staged)?;
        super::check_binary(&staged.join(FFMPEG), "-version")?;
        super::check_binary(&staged.join(FFPROBE), "-version")?;
        publish_bundle(&staged, &target)?;
        let executable = target.join(FFMPEG);
        tracing::info!("FFmpeg installed to {}", executable.display());
        Ok(executable)
    })
    .await?
}

fn stage_archive(archive_path: &Path, target: &Path) -> anyhow::Result<()> {
    let mut archive = File::open(archive_path)?;
    let mut hasher = Sha256::new();
    io::copy(&mut archive, &mut hasher)?;
    let actual = hex::encode(hasher.finalize());
    anyhow::ensure!(
        actual == ARCHIVE_SHA256,
        "Shutter Encoder FFmpeg archive SHA-256 mismatch (expected {ARCHIVE_SHA256}, got {actual})"
    );
    archive.rewind()?;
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
