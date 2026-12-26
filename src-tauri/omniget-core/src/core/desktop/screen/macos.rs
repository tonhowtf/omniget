use std::ffi::{c_char, c_void};
use std::sync::OnceLock;

use super::{Cursor, Display, Pixels, Size};
use crate::core::desktop::types::{DesktopError, Rect};

const NO_ALPHA_SKIP_FIRST: u32 = 6;
const BYTE_ORDER_32_LITTLE: u32 = 2 << 12;
const INTERPOLATION_LOW: i32 = 2;
const MAX_DISPLAYS: usize = 16;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Area {
    origin: Point,
    width: f64,
    height: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGGetActiveDisplayList(max: u32, ids: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayBounds(display: u32) -> Area;
    fn CGDisplayIsMain(display: u32) -> u32;
    fn CGDisplayCopyDisplayMode(display: u32) -> *const c_void;
    fn CGDisplayModeGetPixelWidth(mode: *const c_void) -> usize;
    fn CGDisplayModeGetPixelHeight(mode: *const c_void) -> usize;
    fn CGDisplayModeRelease(mode: *const c_void);
    fn CGDisplayModeRetain(mode: *const c_void) -> *const c_void;
    fn CGDisplayModeGetWidth(mode: *const c_void) -> usize;
    fn CGDisplayModeGetHeight(mode: *const c_void) -> usize;
    fn CGDisplayModeGetRefreshRate(mode: *const c_void) -> f64;
    fn CGDisplayModeIsUsableForDesktopGUI(mode: *const c_void) -> bool;
    fn CGDisplayCopyAllDisplayModes(display: u32, options: *const c_void) -> *const c_void;
    static kCGDisplayShowDuplicateLowResolutionModes: *const c_void;
    fn CGBeginDisplayConfiguration(configuration: *mut *mut c_void) -> i32;
    fn CGConfigureDisplayWithDisplayMode(
        configuration: *mut c_void,
        display: u32,
        mode: *const c_void,
        options: *const c_void,
    ) -> i32;
    fn CGCancelDisplayConfiguration(configuration: *mut c_void) -> i32;
    fn CGCompleteDisplayConfiguration(configuration: *mut c_void, option: u32) -> i32;
    fn CGColorSpaceCreateDeviceRGB() -> *const c_void;
    fn CGColorSpaceRelease(space: *const c_void);
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: *const c_void,
        info: u32,
    ) -> *mut c_void;
    fn CGContextSetInterpolationQuality(context: *mut c_void, quality: i32);
    fn CGContextDrawImage(context: *mut c_void, area: Area, image: *const c_void);
    fn CGContextRelease(context: *mut c_void);
    fn CGImageRelease(image: *const c_void);
    fn CGEventCreate(source: *const c_void) -> *const c_void;
    fn CGEventGetLocation(event: *const c_void) -> Point;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(object: *const c_void);
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: isize,
        key_calls: *const c_void,
        value_calls: *const c_void,
    ) -> *const c_void;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    static kCFBooleanTrue: *const c_void;
}

extern "C" {
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

type CreateDisplayImage = unsafe extern "C" fn(u32) -> *const c_void;

// WHY: recent SDKs hide this call from headers while the system still ships it, so it is resolved at run time.
fn create_display_image() -> Option<CreateDisplayImage> {
    static FOUND: OnceLock<Option<CreateDisplayImage>> = OnceLock::new();
    *FOUND.get_or_init(|| {
        const DEFAULT: *mut c_void = -2isize as *mut c_void;
        // SAFETY: the name is a valid C string and a found symbol has the documented signature.
        unsafe {
            let symbol = dlsym(DEFAULT, c"CGDisplayCreateImage".as_ptr());
            (!symbol.is_null())
                .then(|| std::mem::transmute::<*mut c_void, CreateDisplayImage>(symbol))
        }
    })
}

pub fn displays() -> Result<Vec<Display>, DesktopError> {
    let mut ids = [0u32; MAX_DISPLAYS];
    let mut count = 0u32;
    // SAFETY: ids has room for the advertised number of entries.
    let status =
        unsafe { CGGetActiveDisplayList(MAX_DISPLAYS as u32, ids.as_mut_ptr(), &mut count) };
    if status != 0 {
        return Err(DesktopError::CaptureFailed(format!(
            "macOS could not list the displays ({status})"
        )));
    }
    Ok(ids[..(count as usize).min(MAX_DISPLAYS)]
        .iter()
        .enumerate()
        .map(|(position, &id)| {
            // SAFETY: id was just returned as an active display; the mode is released after reading.
            let (area, main, pixels) = unsafe {
                let area = CGDisplayBounds(id);
                let mode = CGDisplayCopyDisplayMode(id);
                let pixels = if mode.is_null() {
                    (area.width as u32, area.height as u32)
                } else {
                    let size = (
                        CGDisplayModeGetPixelWidth(mode) as u32,
                        CGDisplayModeGetPixelHeight(mode) as u32,
                    );
                    CGDisplayModeRelease(mode);
                    size
                };
                (area, CGDisplayIsMain(id) != 0, pixels)
            };
            let scale = if area.width > 0.0 {
                f64::from(pixels.0) / area.width
            } else {
                1.0
            };
            Display {
                index: position as u32,
                name: String::new(),
                bounds: Rect {
                    x: area.origin.x,
                    y: area.origin.y,
                    w: area.width,
                    h: area.height,
                },
                width: pixels.0,
                height: pixels.1,
                scale,
                primary: main,
                handle: (u64::from(id) << 32) | position as u64,
            }
        })
        .collect())
}

pub struct Grabber {
    display: u32,
    size: (u32, u32),
    create: CreateDisplayImage,
}

impl Grabber {
    pub fn new(display: &Display, size: (u32, u32)) -> Result<Self, DesktopError> {
        // SAFETY: read-only query of the Screen Recording permission.
        if !unsafe { CGPreflightScreenCaptureAccess() } {
            return Err(DesktopError::PermissionDenied(
                "macOS Screen Recording permission is required to show this screen".into(),
            ));
        }
        let create = create_display_image().ok_or_else(|| {
            DesktopError::UnsupportedPlatform("this macOS has no direct screen capture".into())
        })?;
        Ok(Self {
            display: display_id(display),
            size,
            create,
        })
    }

    pub fn grab(&mut self, into: &mut Pixels) -> Result<(), DesktopError> {
        let (width, height) = (self.size.0 as usize, self.size.1 as usize);
        let stride = width * 4;
        into.width = self.size.0;
        into.height = self.size.1;
        into.stride = stride;
        into.bgra.resize(stride * height, 0);
        // SAFETY: the context draws into a buffer of stride * height bytes that outlives it, and every object is released.
        unsafe {
            let image = (self.create)(self.display);
            if image.is_null() {
                return Err(DesktopError::CaptureFailed(
                    "macOS returned no image for this display".into(),
                ));
            }
            let space = CGColorSpaceCreateDeviceRGB();
            let context = CGBitmapContextCreate(
                into.bgra.as_mut_ptr().cast(),
                width,
                height,
                8,
                stride,
                space,
                NO_ALPHA_SKIP_FIRST | BYTE_ORDER_32_LITTLE,
            );
            CGColorSpaceRelease(space);
            if context.is_null() {
                CGImageRelease(image);
                return Err(DesktopError::CaptureFailed(
                    "macOS could not create the capture buffer".into(),
                ));
            }
            CGContextSetInterpolationQuality(context, INTERPOLATION_LOW);
            CGContextDrawImage(
                context,
                Area {
                    origin: Point::default(),
                    width: width as f64,
                    height: height as f64,
                },
                image,
            );
            CGContextRelease(context);
            CGImageRelease(image);
        }
        Ok(())
    }
}

const FOR_THIS_APP_ONLY: u32 = 0;

struct Mode(*const c_void);

// SAFETY: display modes are immutable CoreFoundation objects that may be used from any thread.
unsafe impl Send for Mode {}
// SAFETY: as above; nothing here changes a mode after it is created.
unsafe impl Sync for Mode {}

impl Mode {
    fn size(&self) -> Size {
        // SAFETY: the mode is retained for as long as self lives.
        unsafe {
            Size {
                width: CGDisplayModeGetWidth(self.0) as u32,
                height: CGDisplayModeGetHeight(self.0) as u32,
            }
        }
    }

    fn sharpness(&self) -> (usize, u32) {
        // SAFETY: the mode is retained for as long as self lives.
        unsafe {
            (
                CGDisplayModeGetPixelWidth(self.0),
                CGDisplayModeGetRefreshRate(self.0) as u32,
            )
        }
    }

    fn apply(&self, display: u32) -> bool {
        let mut configuration = std::ptr::null_mut();
        // SAFETY: a configuration that began is either completed or cancelled, exactly once.
        unsafe {
            if CGBeginDisplayConfiguration(&mut configuration) != 0 {
                return false;
            }
            if CGConfigureDisplayWithDisplayMode(configuration, display, self.0, std::ptr::null())
                != 0
            {
                CGCancelDisplayConfiguration(configuration);
                return false;
            }
            CGCompleteDisplayConfiguration(configuration, FOR_THIS_APP_ONLY) == 0
        }
    }
}

impl Drop for Mode {
    fn drop(&mut self) {
        // SAFETY: each Mode owns one reference.
        unsafe { CGDisplayModeRelease(self.0) };
    }
}

fn display_id(display: &Display) -> u32 {
    (display.handle >> 32) as u32
}

fn modes(display: u32) -> Vec<Mode> {
    // SAFETY: the options and the array are released here; every mode kept is retained first.
    unsafe {
        let options = CFDictionaryCreate(
            std::ptr::null(),
            &kCGDisplayShowDuplicateLowResolutionModes,
            &kCFBooleanTrue,
            1,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        );
        let found = CGDisplayCopyAllDisplayModes(display, options);
        if !options.is_null() {
            CFRelease(options);
        }
        if found.is_null() {
            return Vec::new();
        }
        let modes = (0..CFArrayGetCount(found))
            .map(|index| CFArrayGetValueAtIndex(found, index))
            .filter(|mode| !mode.is_null() && CGDisplayModeIsUsableForDesktopGUI(*mode))
            .map(|mode| Mode(CGDisplayModeRetain(mode)))
            .collect();
        CFRelease(found);
        modes
    }
}

pub fn sizes(display: &Display) -> Result<Vec<Size>, DesktopError> {
    Ok(modes(display_id(display)).iter().map(Mode::size).collect())
}

pub struct Before {
    display: u32,
    mode: Mode,
}

impl Before {
    pub fn of(display: &Display) -> Result<Self, DesktopError> {
        let display = display_id(display);
        // SAFETY: returns a reference that Mode releases, or null.
        let mode = unsafe { CGDisplayCopyDisplayMode(display) };
        if mode.is_null() {
            return Err(DesktopError::ActionFailed(
                "macOS did not tell the resolution in use".into(),
            ));
        }
        Ok(Self {
            display,
            mode: Mode(mode),
        })
    }

    pub fn is_of(&self, display: &Display) -> bool {
        self.display == display_id(display)
    }

    pub fn change(&self, size: Size) -> Result<(), DesktopError> {
        modes(self.display)
            .into_iter()
            .filter(|mode| mode.size() == size)
            .max_by_key(Mode::sharpness)
            .is_some_and(|mode| mode.apply(self.display))
            .then_some(())
            .ok_or_else(|| {
                DesktopError::ActionFailed(format!(
                    "macOS did not accept {} x {}",
                    size.width, size.height
                ))
            })
    }

    pub fn restore(&self) {
        self.mode.apply(self.display);
    }
}

pub fn cursor() -> Option<Cursor> {
    // SAFETY: an empty event reports the current pointer location and is released after reading.
    let point = unsafe {
        let event = CGEventCreate(std::ptr::null());
        if event.is_null() {
            return None;
        }
        let point = CGEventGetLocation(event);
        CFRelease(event);
        point
    };
    Some(Cursor {
        x: point.x,
        y: point.y,
        shape: "default".into(),
    })
}

pub fn protected_desktop() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_mac_lists_its_displays_with_pixel_sizes() {
        let Ok(found) = displays() else { return };
        for display in found {
            assert!(display.width >= display.bounds.w as u32);
            assert!(display.scale >= 1.0);
        }
    }

    #[test]
    fn the_capture_symbol_is_still_there() {
        assert!(create_display_image().is_some());
    }
}
