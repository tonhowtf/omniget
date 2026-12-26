use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use crate::error::{LinkError, Result};
use crate::files::numbered;
use crate::says;
use crate::video::flv::{file_head, tag, Unit};
use crate::video::{Head, CHUNK, CONFIG};

pub struct Recorder {
    file: std::io::BufWriter<std::fs::File>,
    raw: PathBuf,
    first: PathBuf,
    part: u32,
    target: PathBuf,
    config: Vec<u8>,
    first_ts: Option<u32>,
    frames: u64,
}

impl Recorder {
    pub fn start(target: PathBuf, config: Vec<u8>) -> Result<Self> {
        Self::part(target, 1, config)
    }

    pub fn next(&self, config: &[u8]) -> Result<Self> {
        Self::part(self.first.clone(), self.part + 1, config.to_vec())
    }

    fn part(first: PathBuf, part: u32, config: Vec<u8>) -> Result<Self> {
        let target = if part == 1 {
            first.clone()
        } else {
            numbered(&first, part)
        };
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let raw = target.with_extension("recording.flv");
        let mut file = std::io::BufWriter::new(std::fs::File::create(&raw)?);
        file.write_all(&file_head())?;
        file.write_all(&tag(&Unit::Config(config.clone())))?;
        Ok(Self {
            file,
            raw,
            first,
            part,
            target,
            config,
            first_ts: None,
            frames: 0,
        })
    }

    pub fn take(&mut self, head: &Head, body: &[u8]) -> Result<bool> {
        match head.kind {
            CONFIG if self.config != body => Ok(false),
            CHUNK => {
                let key = head.flags & 1 != 0;
                if self.first_ts.is_none() && !key {
                    return Ok(true);
                }
                let start = *self.first_ts.get_or_insert(head.ts_ms);
                self.file.write_all(&tag(&Unit::Frame {
                    key,
                    ts: head.ts_ms.wrapping_sub(start),
                    data: body.to_vec(),
                }))?;
                self.frames += 1;
                Ok(true)
            }
            _ => Ok(true),
        }
    }

    pub async fn finish(mut self, ffmpeg: Option<&Path>) -> Result<PathBuf> {
        self.file.flush()?;
        drop(self.file);
        if self.frames == 0 {
            let _ = std::fs::remove_file(&self.raw);
            return Err(LinkError::NotFound(says::NOTHING_RECORDED.into()));
        }
        let Some(ffmpeg) = ffmpeg else {
            return Ok(self.raw);
        };
        let done = omniget_core::core::process::command(ffmpeg)
            .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y", "-i"])
            .arg(&self.raw)
            .args(["-c", "copy", "-movflags", "+faststart"])
            .arg(&self.target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status();
        match tokio::time::timeout(Duration::from_secs(300), done).await {
            Ok(Ok(status)) if status.success() => {
                let _ = std::fs::remove_file(&self.raw);
                Ok(self.target)
            }
            _ => Ok(self.raw),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::BANDS;

    fn head(kind: u8, flags: u8, ts_ms: u32) -> Head {
        Head {
            kind,
            flags,
            display: 0,
            seq: 0,
            ts_ms,
            width: 1280,
            height: 720,
        }
    }

    #[tokio::test]
    async fn a_picture_of_another_size_goes_on_in_another_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Office 10-30.mp4");
        let (small, large) = (
            [1, 0x42, 0, 30, 0xFF, 0xE1, 0],
            [1, 0x64, 0, 40, 0xFF, 0xE1, 0],
        );
        let mut first = Recorder::start(target.clone(), small.to_vec()).unwrap();
        assert!(first.take(&head(CONFIG, 0, 0), &small).unwrap());
        assert!(first.take(&head(CHUNK, 1, 40), b"picture").unwrap());
        assert!(first.take(&head(BANDS, 0, 60), b"jpeg").unwrap());
        assert!(!first.take(&head(CONFIG, 0, 80), &large).unwrap());
        let mut second = first.next(&large).unwrap();
        assert!(second.take(&head(CONFIG, 0, 80), &large).unwrap());
        assert!(second.take(&head(CHUNK, 1, 90), b"picture").unwrap());
        let third = second.next(&small).unwrap();
        let name = |path: PathBuf| path.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(
            name(first.finish(None).await.unwrap()),
            "Office 10-30.recording.flv"
        );
        assert_eq!(
            name(second.finish(None).await.unwrap()),
            "Office 10-30 (2).recording.flv"
        );
        assert!(third.finish(None).await.is_err(), "it has no picture yet");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
