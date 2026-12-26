#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod platform;
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
#[path = "unsupported.rs"]
mod platform;

use serde::{Deserialize, Serialize};

use super::types::{DesktopError, Rect};

#[cfg(target_os = "windows")]
pub use platform::DpiScope;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    pub index: u32,
    pub name: String,
    pub bounds: Rect,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub primary: bool,
    #[serde(skip)]
    pub handle: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Display {
    pub fn size(&self) -> Size {
        Size {
            width: self.bounds.w as u32,
            height: self.bounds.h as u32,
        }
    }

    pub fn fit(&self, max_side: u32) -> (u32, u32) {
        fit(self.width, self.height, max_side)
    }

    pub fn point(&self, u: f64, v: f64) -> (f64, f64) {
        let inside = |fraction: f64, size: f64| {
            let fraction = if fraction.is_finite() { fraction } else { 0.0 };
            (fraction.clamp(0.0, 1.0) * size).min((size - 1.0).max(0.0))
        };
        (
            self.bounds.x + inside(u, self.bounds.w),
            self.bounds.y + inside(v, self.bounds.h),
        )
    }
}

pub fn fit(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    let longest = width.max(height).max(1);
    if max_side == 0 || longest <= max_side {
        return (even(width), even(height));
    }
    let scaled =
        |side: u32| (u64::from(side) * u64::from(max_side) / u64::from(longest)).max(2) as u32;
    (even(scaled(width)), even(scaled(height)))
}

fn even(side: u32) -> u32 {
    (side & !1).max(2)
}

#[derive(Debug, Clone, Default)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub bgra: Vec<u8>,
}

impl Pixels {
    pub fn row(&self, y: u32) -> &[u8] {
        let start = y as usize * self.stride;
        &self.bgra[start..start + self.width as usize * 4]
    }

    pub fn to_image(&self) -> image::DynamicImage {
        let mut rgb = Vec::with_capacity(self.width as usize * self.height as usize * 3);
        for y in 0..self.height {
            for px in self.row(y).chunks_exact(4) {
                rgb.extend_from_slice(&[px[2], px[1], px[0]]);
            }
        }
        image::RgbImage::from_raw(self.width, self.height, rgb)
            .map(image::DynamicImage::ImageRgb8)
            .unwrap_or_else(|| image::DynamicImage::new_rgb8(self.width.max(1), self.height.max(1)))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cursor {
    pub x: f64,
    pub y: f64,
    pub shape: String,
}

pub fn displays() -> Result<Vec<Display>, DesktopError> {
    let mut found = platform::displays()?;
    if found.is_empty() {
        return Err(DesktopError::CaptureFailed("no active display".into()));
    }
    found.sort_by(|a, b| {
        b.primary
            .cmp(&a.primary)
            .then(a.bounds.x.total_cmp(&b.bounds.x))
            .then(a.bounds.y.total_cmp(&b.bounds.y))
    });
    for (index, display) in found.iter_mut().enumerate() {
        display.index = index as u32;
    }
    Ok(found)
}

pub struct Grabber {
    inner: platform::Grabber,
}

impl Grabber {
    pub fn new(display: &Display, size: (u32, u32)) -> Result<Self, DesktopError> {
        Ok(Self {
            inner: platform::Grabber::new(display, size)?,
        })
    }

    pub fn grab(&mut self, into: &mut Pixels) -> Result<(), DesktopError> {
        self.inner.grab(into)
    }
}

const SMALLEST_SIDE: u32 = 600;
const MAX_SIZES: usize = 40;

pub fn sizes(display: &Display) -> Result<Vec<Size>, DesktopError> {
    Ok(offered(platform::sizes(display)?, display.size()))
}

fn offered(mut found: Vec<Size>, now: Size) -> Vec<Size> {
    found.retain(|s| s.width.min(s.height) >= SMALLEST_SIDE && *s != now);
    found.sort_by_key(|s| std::cmp::Reverse((u64::from(s.width) * u64::from(s.height), s.width)));
    found.dedup();
    found.truncate(MAX_SIZES - 1);
    let place = found
        .iter()
        .position(|s| {
            u64::from(s.width) * u64::from(s.height) < u64::from(now.width) * u64::from(now.height)
        })
        .unwrap_or(found.len());
    found.insert(place, now);
    found
}

pub struct Resized {
    before: platform::Before,
}

impl Resized {
    pub fn new(display: &Display) -> Result<Self, DesktopError> {
        Ok(Self {
            before: platform::Before::of(display)?,
        })
    }

    pub fn is_of(&self, display: &Display) -> bool {
        self.before.is_of(display)
    }

    pub fn set(&self, size: Size) -> Result<(), DesktopError> {
        self.before.change(size)
    }
}

impl Drop for Resized {
    fn drop(&mut self) {
        self.before.restore();
    }
}

pub fn put_back(display: &Display, usual: Size) -> Result<(), DesktopError> {
    let before = platform::Before::of(display)?;
    if cfg!(target_os = "windows") {
        before.restore();
        return Ok(());
    }
    before.change(usual)
}

pub fn grab_once(display: &Display) -> Result<Pixels, DesktopError> {
    let mut pixels = Pixels::default();
    Grabber::new(display, (display.width, display.height))?.grab(&mut pixels)?;
    Ok(pixels)
}

#[cfg(target_os = "linux")]
pub(super) use platform::{connect as x11, wayland, x11_only};

#[cfg(any(target_os = "windows", target_os = "linux"))]
pub fn grab_rect(bounds: Rect) -> Result<Pixels, DesktopError> {
    platform::grab_rect(bounds)
}

pub fn duplication_route(display: &Display) -> Option<(u32, u32)> {
    #[cfg(target_os = "windows")]
    {
        platform::duplication_route(display)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = display;
        None
    }
}

pub fn cursor() -> Option<Cursor> {
    platform::cursor()
}

pub fn protected_desktop() -> bool {
    platform::protected_desktop()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(x: f64, y: f64, w: f64, h: f64) -> Display {
        Display {
            index: 0,
            name: "test".into(),
            bounds: Rect { x, y, w, h },
            width: w as u32,
            height: h as u32,
            scale: 1.0,
            primary: true,
            handle: 0,
        }
    }

    #[test]
    fn sizes_shrink_to_the_limit_and_stay_even() {
        assert_eq!(fit(3840, 2160, 1920), (1920, 1080));
        assert_eq!(fit(1366, 768, 1920), (1366, 768));
        assert_eq!(fit(1365, 767, 0), (1364, 766));
        assert_eq!(fit(1080, 1920, 960), (540, 960));
        assert_eq!(fit(1, 1, 100), (2, 2));
    }

    #[test]
    fn fractions_stay_inside_the_display() {
        let second = display(1920.0, -200.0, 1280.0, 1024.0);
        assert_eq!(second.point(0.0, 0.0), (1920.0, -200.0));
        assert_eq!(second.point(1.0, 1.0), (3199.0, 823.0));
        assert_eq!(second.point(9.0, -4.0), (3199.0, -200.0));
        assert_eq!(second.point(f64::NAN, 0.5), (1920.0, 312.0));
    }

    #[test]
    fn sizes_are_offered_once_from_large_to_small_with_the_one_in_use() {
        let size = |width, height| Size { width, height };
        let found = vec![
            size(1280, 720),
            size(1920, 1080),
            size(640, 480),
            size(1920, 1080),
            size(2560, 1440),
        ];
        assert_eq!(
            offered(found, size(1920, 1080)),
            [size(2560, 1440), size(1920, 1080), size(1280, 720)]
        );
        assert_eq!(offered(Vec::new(), size(320, 200)), [size(320, 200)]);
        let many = (0..100).map(|i| size(1000 + i, 1000)).collect();
        let kept = offered(many, size(800, 600));
        assert_eq!(kept.len(), MAX_SIZES);
        assert_eq!(kept.last(), Some(&size(800, 600)));
    }

    #[test]
    #[ignore = "asks the real screen of this computer for the size it already has"]
    fn the_size_in_use_is_offered_and_accepted() {
        let display = displays().unwrap().remove(0);
        let offered = sizes(&display).unwrap();
        println!("{} offers {offered:?}", display.name);
        assert!(offered.contains(&display.size()));
        let resized = Resized::new(&display).unwrap();
        assert!(resized.is_of(&display));
        resized.set(display.size()).unwrap();
        assert!(resized
            .set(Size {
                width: 123,
                height: 77
            })
            .is_err());
        drop(resized);
        assert_eq!(displays().unwrap()[0].size(), display.size());
    }

    #[test]
    fn pixels_become_rgb_and_skip_the_padding() {
        let pixels = Pixels {
            width: 1,
            height: 2,
            stride: 8,
            bgra: vec![1, 2, 3, 0, 9, 9, 9, 9, 4, 5, 6, 0, 9, 9, 9, 9],
        };
        let image = pixels.to_image().to_rgb8();
        assert_eq!(image.get_pixel(0, 0).0, [3, 2, 1]);
        assert_eq!(image.get_pixel(0, 1).0, [6, 5, 4]);
    }
}
