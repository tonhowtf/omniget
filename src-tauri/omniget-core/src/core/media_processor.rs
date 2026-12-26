pub fn check_ffmpeg() -> bool {
    crate::core::process::std_command("ffmpeg")
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

const NO_SOUND: &str = "This video has no sound, so there is no audio to save.";

#[derive(Debug, PartialEq, Eq)]
enum AudioStep {
    AlreadyAudio,
    Extract {
        ext: &'static str,
        codec: Vec<&'static str>,
    },
}

fn audio_step(
    streams: &[crate::core::ffmpeg::StreamInfo],
    format: &str,
) -> Result<AudioStep, String> {
    let has_picture = streams.iter().any(|s| {
        s.codec_type == "video" && !matches!(s.codec_name.as_str(), "mjpeg" | "png" | "webp")
    });
    if !has_picture {
        return Ok(AudioStep::AlreadyAudio);
    }
    let sound = streams
        .iter()
        .find(|s| s.codec_type == "audio")
        .ok_or(NO_SOUND)?
        .codec_name
        .as_str();
    let (ext, encoder, same) = match format {
        "mp3" => (
            "mp3",
            vec!["-c:a", "libmp3lame", "-q:a", "0"],
            sound == "mp3",
        ),
        "opus" => (
            "opus",
            vec!["-c:a", "libopus", "-b:a", "160k"],
            sound == "opus",
        ),
        "flac" => ("flac", vec!["-c:a", "flac"], sound == "flac"),
        "wav" => ("wav", vec!["-c:a", "pcm_s16le"], false),
        _ => ("m4a", vec!["-c:a", "aac", "-b:a", "192k"], sound == "aac"),
    };
    Ok(AudioStep::Extract {
        ext,
        codec: if same { vec!["-c:a", "copy"] } else { encoder },
    })
}

pub async fn keep_only_audio(
    path: &std::path::Path,
    format: &str,
) -> Result<Option<std::path::PathBuf>, String> {
    let Ok(probe) = crate::core::ffmpeg::probe(path).await else {
        return Ok(None);
    };
    let AudioStep::Extract { ext, codec } = audio_step(&probe.streams, format)? else {
        return Ok(None);
    };
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let temp = path.with_file_name(format!("{stem}.sound.{ext}"));
    let wanted = path.with_extension(ext);
    let mut target = wanted.clone();
    let mut n = 2;
    while target.exists() {
        target = crate::core::global_dl::jobs::numbered(&wanted, n);
        n += 1;
    }
    let status = crate::core::process::command("ffmpeg")
        .kill_on_drop(true)
        .args(["-y", "-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-vn"])
        .args(codec)
        .arg(&temp)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await
        .map_err(|e| format!("Failed to run ffmpeg: {e}"))?;
    if !status.success() {
        let _ = std::fs::remove_file(&temp);
        return Err("ffmpeg could not take the audio out of this video.".into());
    }
    std::fs::rename(&temp, &target).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(path);
    Ok(Some(target))
}

pub async fn keep_only_audio_in(folder: &std::path::Path, format: &str) -> Result<usize, String> {
    let mut videos: Vec<std::path::PathBuf> = std::fs::read_dir(folder)
        .map_err(|e| e.to_string())?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.is_file())
        .collect();
    videos.sort();
    let mut kept = 0;
    let mut silent = Vec::new();
    for video in videos {
        match keep_only_audio(&video, format).await {
            Ok(Some(_)) => kept += 1,
            Ok(None) => {}
            Err(error) if error == NO_SOUND => silent.push(video),
            Err(error) => return Err(error),
        }
    }
    if kept == 0 {
        return Err(NO_SOUND.into());
    }
    for video in silent {
        let _ = std::fs::remove_file(video);
    }
    Ok(kept)
}

pub async fn finish_download(
    mut saved: crate::models::media::DownloadResult,
    platform: &str,
    mode: Option<&str>,
    format: Option<&str>,
) -> Result<crate::models::media::DownloadResult, String> {
    if !matches!(mode, Some("audio" | "audio_only")) {
        return Ok(saved);
    }
    let format = format.unwrap_or("m4a");
    if saved.file_path.is_file() {
        if let Some(sound) = keep_only_audio(&saved.file_path, format).await? {
            saved.file_size_bytes = std::fs::metadata(&sound).map_or(0, |m| m.len());
            saved.file_path = sound;
        }
    } else if platform == "instagram" && saved.file_path.is_dir() {
        keep_only_audio_in(&saved.file_path, format).await?;
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn streams(all: &[(&str, &str)]) -> Vec<crate::core::ffmpeg::StreamInfo> {
        all.iter()
            .map(|(kind, codec)| {
                serde_json::from_value(serde_json::json!({
                    "index": 0, "codec_type": kind, "codec_name": codec, "codec_long_name": "",
                    "width": null, "height": null, "fps": null, "bit_rate": null,
                    "sample_rate": null, "channels": null
                }))
                .unwrap()
            })
            .collect()
    }

    #[test]
    fn a_video_saved_for_its_sound_keeps_only_the_sound() {
        let video = streams(&[("video", "h264"), ("audio", "aac")]);
        assert_eq!(
            audio_step(&video, "m4a"),
            Ok(AudioStep::Extract {
                ext: "m4a",
                codec: vec!["-c:a", "copy"]
            })
        );
        assert!(matches!(
            audio_step(&video, "mp3"),
            Ok(AudioStep::Extract { ext: "mp3", codec }) if codec.contains(&"libmp3lame")
        ));
    }

    #[test]
    fn a_song_with_a_cover_is_left_alone() {
        let song = streams(&[("audio", "mp3"), ("video", "mjpeg")]);
        assert_eq!(audio_step(&song, "mp3"), Ok(AudioStep::AlreadyAudio));
    }

    #[test]
    fn a_silent_video_says_so() {
        assert_eq!(
            audio_step(&streams(&[("video", "h264")]), "mp3"),
            Err(NO_SOUND.into())
        );
    }

    #[tokio::test]
    async fn a_folder_of_videos_becomes_a_folder_of_sounds() {
        if !crate::core::ffmpeg::is_ffmpeg_available().await {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        for (name, sound) in [("01.mp4", true), ("02.mp4", false)] {
            let mut make = crate::core::process::command("ffmpeg");
            make.args(["-y", "-v", "error", "-f", "lavfi", "-i"])
                .arg("color=s=64x64:d=1");
            if sound {
                make.args(["-f", "lavfi", "-i", "sine=d=1", "-shortest"]);
            }
            let made = make.arg(dir.path().join(name)).status().await.unwrap();
            assert!(made.success());
        }
        assert_eq!(keep_only_audio_in(dir.path(), "m4a").await, Ok(1));
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["01.m4a"]);
    }

    #[tokio::test]
    async fn the_video_file_is_replaced_by_the_audio_file() {
        if !crate::core::ffmpeg::is_ffmpeg_available().await {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("clip.mp4");
        let made = crate::core::process::command("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=s=64x64:d=1",
            ])
            .args(["-f", "lavfi", "-i", "sine=d=1", "-shortest"])
            .arg(&video)
            .status()
            .await
            .unwrap();
        assert!(made.success());
        let audio = keep_only_audio(&video, "m4a").await.unwrap().unwrap();
        assert_eq!(audio, dir.path().join("clip.m4a"));
        assert!(audio.exists() && !video.exists());
        assert_eq!(keep_only_audio(&audio, "m4a").await, Ok(None));
    }

    #[tokio::test]
    async fn every_program_that_downloads_only_the_sound_delivers_only_the_sound() {
        if !crate::core::ffmpeg::is_ffmpeg_available().await {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("clip.mp4");
        let made = crate::core::process::command("ffmpeg")
            .args(["-y", "-v", "error", "-f", "lavfi", "-i"])
            .arg("color=s=64x64:d=1")
            .args(["-f", "lavfi", "-i", "sine=d=1", "-shortest"])
            .arg(&video)
            .status()
            .await
            .unwrap();
        assert!(made.success());
        let saved = |path: &std::path::Path| crate::models::media::DownloadResult {
            file_path: path.to_path_buf(),
            file_size_bytes: 1,
            duration_seconds: 1.0,
            torrent_id: None,
        };
        let same = finish_download(saved(&video), "twitter", None, None)
            .await
            .unwrap();
        assert_eq!(same.file_path, video);
        let sound = finish_download(saved(&video), "twitter", Some("audio"), Some("mp3"))
            .await
            .unwrap();
        assert_eq!(sound.file_path, dir.path().join("clip.mp3"));
        assert_eq!(
            sound.file_size_bytes,
            std::fs::metadata(&sound.file_path).unwrap().len()
        );
        assert!(!video.exists());
    }
}
