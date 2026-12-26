use tokio::io::{AsyncRead, AsyncReadExt};

use crate::error::{LinkError, Result};

const MAX_TAG: usize = 16 * 1024 * 1024;
const VIDEO_TAG: u8 = 9;
const AVC: u8 = 7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unit {
    Config(Vec<u8>),
    Frame { key: bool, ts: u32, data: Vec<u8> },
}

pub struct Reader<R> {
    inner: R,
    started: bool,
}

impl<R: AsyncRead + Unpin> Reader<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            started: false,
        }
    }

    pub async fn next(&mut self) -> Result<Unit> {
        if !self.started {
            let mut head = [0u8; 13];
            self.inner.read_exact(&mut head).await?;
            if &head[..3] != b"FLV" {
                return Err(LinkError::Protocol("the encoder sent no video".into()));
            }
            self.started = true;
        }
        loop {
            let mut head = [0u8; 11];
            self.inner.read_exact(&mut head).await?;
            let size =
                usize::from(head[1]) << 16 | usize::from(head[2]) << 8 | usize::from(head[3]);
            if size > MAX_TAG {
                return Err(LinkError::Protocol("oversized video packet".into()));
            }
            let ts = u32::from_be_bytes([head[7], head[4], head[5], head[6]]);
            let mut body = vec![0u8; size + 4];
            self.inner.read_exact(&mut body).await?;
            body.truncate(size);
            if head[0] & 0x1F != VIDEO_TAG || size < 5 || body[0] & 0x0F != AVC {
                continue;
            }
            let key = body[0] >> 4 == 1;
            let kind = body[1];
            body.drain(..5);
            match kind {
                0 if body.len() >= 7 => return Ok(Unit::Config(body)),
                1 if !body.is_empty() => {
                    return Ok(Unit::Frame {
                        key,
                        ts,
                        data: body,
                    })
                }
                _ => {}
            }
        }
    }
}

pub fn file_head() -> Vec<u8> {
    vec![b'F', b'L', b'V', 1, 1, 0, 0, 0, 9, 0, 0, 0, 0]
}

pub fn tag(unit: &Unit) -> Vec<u8> {
    let (first, kind, ts, data) = match unit {
        Unit::Config(data) => (0x17, 0, 0, data),
        Unit::Frame { key, ts, data } => (if *key { 0x17 } else { 0x27 }, 1, *ts, data),
    };
    let size = data.len() + 5;
    let [ts_high, ts_a, ts_b, ts_c] = ts.to_be_bytes();
    let mut out = Vec::with_capacity(size + 15);
    out.extend_from_slice(&[
        VIDEO_TAG,
        (size >> 16) as u8,
        (size >> 8) as u8,
        size as u8,
        ts_a,
        ts_b,
        ts_c,
        ts_high,
        0,
        0,
        0,
        first,
        kind,
        0,
        0,
        0,
    ]);
    out.extend_from_slice(data);
    out.extend_from_slice(&((size + 11) as u32).to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn what_is_written_reads_back() {
        let config = Unit::Config(vec![1, 0x64, 0, 0x28, 0xFF, 0xE1, 0, 0]);
        let first = Unit::Frame {
            key: true,
            ts: 40,
            data: vec![0, 0, 0, 1, 0x65],
        };
        let late = Unit::Frame {
            key: false,
            ts: 0x0102_0304,
            data: vec![7; 70_000],
        };
        let mut bytes = file_head();
        for unit in [&config, &first, &late] {
            bytes.extend(tag(unit));
        }
        let mut reader = Reader::new(bytes.as_slice());
        assert_eq!(reader.next().await.unwrap(), config);
        assert_eq!(reader.next().await.unwrap(), first);
        assert_eq!(reader.next().await.unwrap(), late);
        assert!(matches!(reader.next().await, Err(LinkError::Closed)));
    }

    #[tokio::test]
    async fn noise_and_other_tags_do_not_become_frames() {
        let mut bytes = file_head();
        bytes.extend([18, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 9, 9, 0, 0, 0, 13]);
        bytes.extend(tag(&Unit::Frame {
            key: true,
            ts: 1,
            data: vec![5],
        }));
        let mut reader = Reader::new(bytes.as_slice());
        assert!(matches!(
            reader.next().await.unwrap(),
            Unit::Frame {
                key: true,
                ts: 1,
                ..
            }
        ));
        let mut reader = Reader::new(&b"not a video at all"[..]);
        assert!(reader.next().await.is_err());
    }
}
