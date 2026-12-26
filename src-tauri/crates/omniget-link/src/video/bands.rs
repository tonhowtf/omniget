use image::codecs::jpeg::JpegEncoder;
use image::ExtendedColorType;
use omniget_core::core::desktop::screen::Pixels;

use crate::error::{LinkError, Result};

const BAND: u32 = 64;
const WORKERS: usize = 4;

#[derive(Default)]
pub struct Bands {
    size: (u32, u32),
    seen: Vec<u64>,
}

impl Bands {
    pub fn forget(&mut self) {
        self.seen.clear();
    }

    pub fn encode(&mut self, pixels: &Pixels, quality: u8) -> Result<Option<Vec<u8>>> {
        if pixels.width == 0 || pixels.height == 0 {
            return Ok(None);
        }
        let count = pixels.height.div_ceil(BAND) as usize;
        if self.size != (pixels.width, pixels.height) || self.seen.len() != count {
            self.size = (pixels.width, pixels.height);
            self.seen = vec![0; count];
        }
        let mut changed = Vec::new();
        for at in 0..count {
            let hash = fingerprint(pixels, at as u32 * BAND);
            if self.seen[at] != hash {
                self.seen[at] = hash;
                changed.push(at as u32 * BAND);
            }
        }
        if changed.is_empty() {
            return Ok(None);
        }
        let share = changed.len().div_ceil(WORKERS);
        let parts: Vec<Result<Vec<u8>>> = std::thread::scope(|scope| {
            let jobs: Vec<_> = changed
                .chunks(share)
                .map(|tops| scope.spawn(move || pack(pixels, tops, quality)))
                .collect();
            jobs.into_iter()
                .map(|job| {
                    job.join()
                        .unwrap_or_else(|_| Err(LinkError::Io("the picture encoder failed".into())))
                })
                .collect()
        });
        let mut out = Vec::new();
        for part in parts {
            out.extend(part?);
        }
        Ok(Some(out))
    }
}

fn height_of(pixels: &Pixels, top: u32) -> u32 {
    BAND.min(pixels.height - top)
}

fn fingerprint(pixels: &Pixels, top: u32) -> u64 {
    let mut hash = xxhash_rust::xxh3::Xxh3::new();
    for y in top..top + height_of(pixels, top) {
        hash.update(pixels.row(y));
    }
    hash.digest().max(1)
}

fn pack(pixels: &Pixels, tops: &[u32], quality: u8) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut rgb = Vec::with_capacity((pixels.width * BAND * 3) as usize);
    for &top in tops {
        let height = height_of(pixels, top);
        rgb.clear();
        for y in top..top + height {
            for px in pixels.row(y).chunks_exact(4) {
                rgb.extend_from_slice(&[px[2], px[1], px[0]]);
            }
        }
        out.extend_from_slice(&(top as u16).to_be_bytes());
        out.extend_from_slice(&(height as u16).to_be_bytes());
        let length_at = out.len();
        out.extend_from_slice(&[0; 4]);
        JpegEncoder::new_with_quality(&mut out, quality)
            .encode(&rgb, pixels.width, height, ExtendedColorType::Rgb8)
            .map_err(|e| LinkError::Io(e.to_string()))?;
        let length = (out.len() - length_at - 4) as u32;
        out[length_at..length_at + 4].copy_from_slice(&length.to_be_bytes());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32) -> Pixels {
        Pixels {
            width,
            height,
            stride: width as usize * 4,
            bgra: (0..width * height)
                .flat_map(|i| [i as u8, 0, 200, 0])
                .collect(),
        }
    }

    fn tops(packed: &[u8]) -> Vec<(u16, u16)> {
        let mut at = 0;
        let mut out = Vec::new();
        while at < packed.len() {
            let top = u16::from_be_bytes([packed[at], packed[at + 1]]);
            let height = u16::from_be_bytes([packed[at + 2], packed[at + 3]]);
            let size = u32::from_be_bytes(packed[at + 4..at + 8].try_into().unwrap()) as usize;
            let jpeg = &packed[at + 8..at + 8 + size];
            let decoded = image::load_from_memory(jpeg).unwrap();
            assert_eq!(decoded.height(), u32::from(height));
            out.push((top, height));
            at += 8 + size;
        }
        out
    }

    #[test]
    fn only_the_part_that_changed_is_sent() {
        let mut pixels = picture(96, 150);
        let mut bands = Bands::default();
        let first = bands.encode(&pixels, 80).unwrap().unwrap();
        assert_eq!(tops(&first), vec![(0, 64), (64, 64), (128, 22)]);
        assert!(bands.encode(&pixels, 80).unwrap().is_none());
        let at = (70 * 96 + 3) * 4;
        pixels.bgra[at] ^= 0xFF;
        let second = bands.encode(&pixels, 80).unwrap().unwrap();
        assert_eq!(tops(&second), vec![(64, 64)]);
        bands.forget();
        let again = bands.encode(&pixels, 80).unwrap().unwrap();
        assert_eq!(tops(&again).len(), 3);
    }

    #[test]
    fn a_new_size_sends_everything() {
        let mut bands = Bands::default();
        bands.encode(&picture(96, 150), 80).unwrap();
        let packed = bands.encode(&picture(64, 64), 80).unwrap().unwrap();
        assert_eq!(tops(&packed), vec![(0, 64)]);
        assert!(bands.encode(&Pixels::default(), 80).unwrap().is_none());
    }
}
