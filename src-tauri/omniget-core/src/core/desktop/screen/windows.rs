use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_MODE_ROTATION, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED,
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, ChangeDisplaySettingsExW, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
    EnumDisplayMonitors, EnumDisplaySettingsW, GdiFlush, GetDC, GetMonitorInfoW, ReleaseDC,
    SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CDS_TEST,
    DEVMODEW, DIB_RGB_COLORS, DISP_CHANGE_SUCCESSFUL, DM_PELSHEIGHT, DM_PELSWIDTH, HALFTONE,
    HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFOEXW, SRCCOPY,
};
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, OpenInputDesktop, DESKTOP_READOBJECTS,
};
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorInfo, LoadCursorW, CURSORINFO, CURSOR_SHOWING, IDC_APPSTARTING, IDC_ARROW, IDC_CROSS,
    IDC_HAND, IDC_HELP, IDC_IBEAM, IDC_NO, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE,
    IDC_SIZEWE, IDC_WAIT, MONITORINFOF_PRIMARY,
};

use super::{Cursor, Display, Pixels, Size};
use crate::core::desktop::step_in;
use crate::core::desktop::types::{DesktopError, Rect};

pub struct DpiScope(DPI_AWARENESS_CONTEXT);

impl DpiScope {
    pub fn enter() -> Self {
        // SAFETY: changes only the DPI awareness of the current thread and returns the old one.
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for DpiScope {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: restores the context this thread had when the scope started.
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

fn failed(what: &str) -> DesktopError {
    DesktopError::CaptureFailed(format!("{what}: {}", std::io::Error::last_os_error()))
}

fn wide_name(units: &[u16]) -> String {
    let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

pub fn dib_header(width: i32, height: i32) -> BITMAPINFOHEADER {
    BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: -height,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..Default::default()
    }
}

struct ScreenDc(HDC);

impl ScreenDc {
    fn open() -> Result<Self, DesktopError> {
        step_in();
        // SAFETY: a null window asks for the DC of the whole virtual desktop.
        let dc = unsafe { GetDC(std::ptr::null_mut()) };
        if dc.is_null() {
            return Err(failed("open the desktop"));
        }
        Ok(Self(dc))
    }
}

impl Drop for ScreenDc {
    fn drop(&mut self) {
        // SAFETY: released on the thread that obtained it, once.
        unsafe { ReleaseDC(std::ptr::null_mut(), self.0) };
    }
}

struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl Surface {
    fn new(width: i32, height: i32) -> Result<Self, DesktopError> {
        if width <= 0 || height <= 0 || width > 32_768 || height > 32_768 {
            return Err(DesktopError::InvalidInput("invalid capture size".into()));
        }
        let screen = ScreenDc::open()?;
        let info = BITMAPINFO {
            bmiHeader: dib_header(width, height),
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: info outlives the call and bits receives memory owned by the returned bitmap.
        unsafe {
            let dc = CreateCompatibleDC(screen.0);
            if dc.is_null() {
                return Err(failed("create a capture surface"));
            }
            let bitmap = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if bitmap.is_null() || bits.is_null() {
                let error = failed("allocate a capture surface");
                DeleteDC(dc);
                return Err(error);
            }
            let previous = SelectObject(dc, bitmap);
            SetStretchBltMode(dc, HALFTONE);
            Ok(Self {
                dc,
                bitmap,
                previous,
                bits: bits.cast(),
                width,
                height,
            })
        }
    }

    fn copy(&mut self, x: i32, y: i32, w: i32, h: i32) -> Result<(), DesktopError> {
        let screen = ScreenDc::open()?;
        // SAFETY: both device contexts are valid for the duration of the copy.
        let ok = unsafe {
            if (w, h) == (self.width, self.height) {
                BitBlt(self.dc, 0, 0, w, h, screen.0, x, y, SRCCOPY)
            } else {
                StretchBlt(
                    self.dc,
                    0,
                    0,
                    self.width,
                    self.height,
                    screen.0,
                    x,
                    y,
                    w,
                    h,
                    SRCCOPY,
                )
            }
        };
        if ok == 0 {
            return Err(failed("copy the screen"));
        }
        // SAFETY: GDI must finish batched drawing before the bitmap memory is read.
        unsafe { GdiFlush() };
        Ok(())
    }

    fn read(&self, into: &mut Pixels) {
        let stride = self.width as usize * 4;
        let len = stride * self.height as usize;
        // SAFETY: a 32-bit DIB section of this size owns exactly len readable bytes.
        let bytes = unsafe { std::slice::from_raw_parts(self.bits, len) };
        into.width = self.width as u32;
        into.height = self.height as u32;
        into.stride = stride;
        into.bgra.clear();
        into.bgra.extend_from_slice(bytes);
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: the bitmap is deselected before both objects are deleted, each exactly once.
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

pub struct Grabber {
    surface: Surface,
    source: (i32, i32, i32, i32),
}

impl Grabber {
    pub fn new(display: &Display, size: (u32, u32)) -> Result<Self, DesktopError> {
        let _dpi = DpiScope::enter();
        Ok(Self {
            surface: Surface::new(size.0 as i32, size.1 as i32)?,
            source: (
                display.bounds.x as i32,
                display.bounds.y as i32,
                display.width as i32,
                display.height as i32,
            ),
        })
    }

    pub fn grab(&mut self, into: &mut Pixels) -> Result<(), DesktopError> {
        let _dpi = DpiScope::enter();
        let (x, y, w, h) = self.source;
        self.surface.copy(x, y, w, h)?;
        self.surface.read(into);
        Ok(())
    }
}

pub fn grab_rect(bounds: Rect) -> Result<Pixels, DesktopError> {
    let _dpi = DpiScope::enter();
    let (w, h) = (bounds.w.max(1.0) as i32, bounds.h.max(1.0) as i32);
    let mut surface = Surface::new(w, h)?;
    surface.copy(bounds.x as i32, bounds.y as i32, w, h)?;
    let mut pixels = Pixels::default();
    surface.read(&mut pixels);
    Ok(pixels)
}

fn short_name(name: &str) -> &str {
    name.trim_start_matches(r"\\.\")
}

// WHY: desktop duplication hands over a turned screen the way the panel is built, that is, sideways.
fn upright(rotation: DXGI_MODE_ROTATION) -> bool {
    rotation == DXGI_MODE_ROTATION_IDENTITY || rotation == DXGI_MODE_ROTATION_UNSPECIFIED
}

pub fn duplication_route(display: &Display) -> Option<(u32, u32)> {
    // SAFETY: DXGI enumeration only reads adapter and output descriptions through owned COM pointers.
    unsafe {
        let factory = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
        for adapter_index in 0..16 {
            let Ok(adapter) = factory.EnumAdapters1(adapter_index) else {
                break;
            };
            for output_index in 0..16 {
                let Ok(output) = adapter.EnumOutputs(output_index) else {
                    break;
                };
                let Ok(desc) = output.GetDesc() else { continue };
                if short_name(&wide_name(&desc.DeviceName)) == display.name {
                    return upright(desc.Rotation).then_some((adapter_index, output_index));
                }
            }
        }
    }
    None
}

pub fn displays() -> Result<Vec<Display>, DesktopError> {
    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        found: LPARAM,
    ) -> BOOL {
        // SAFETY: found points to the vector on the stack of displays() while the enumeration runs.
        let found = unsafe { &mut *(found as *mut Vec<Display>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: cbSize tells the call that the extended structure is available.
        if unsafe { GetMonitorInfoW(monitor, (&mut info as *mut MONITORINFOEXW).cast()) } == 0 {
            return 1;
        }
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        // SAFETY: both pointers are live for the call; failure leaves the defaults in place.
        unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
        let r = info.monitorInfo.rcMonitor;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w > 0 && h > 0 {
            found.push(Display {
                index: found.len() as u32,
                name: short_name(&wide_name(&info.szDevice)).to_string(),
                bounds: Rect {
                    x: f64::from(r.left),
                    y: f64::from(r.top),
                    w: f64::from(w),
                    h: f64::from(h),
                },
                width: w as u32,
                height: h as u32,
                scale: f64::from(dpi_x) / 96.0,
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                handle: monitor as usize as u64,
            });
        }
        1
    }

    step_in();
    let _dpi = DpiScope::enter();
    let mut found: Vec<Display> = Vec::new();
    // SAFETY: the callback only touches found, which outlives this synchronous call.
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(collect),
            (&mut found as *mut Vec<Display>) as LPARAM,
        );
    }
    Ok(found)
}

const MAX_MODES: u32 = 4096;

fn device_name(display: &Display) -> Vec<u16> {
    format!(r"\\.\{}", display.name)
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect()
}

pub fn sizes(display: &Display) -> Result<Vec<Size>, DesktopError> {
    let _dpi = DpiScope::enter();
    let device = device_name(display);
    Ok((0..MAX_MODES)
        .map_while(|which| {
            let mut mode = DEVMODEW {
                dmSize: size_of::<DEVMODEW>() as u16,
                ..Default::default()
            };
            // SAFETY: the name ends with a terminator and dmSize tells how much may be written.
            let found = unsafe { EnumDisplaySettingsW(device.as_ptr(), which, &mut mode) } != 0;
            found.then_some(mode)
        })
        .filter(|mode| mode.dmBitsPerPel == 32)
        .map(|mode| Size {
            width: mode.dmPelsWidth,
            height: mode.dmPelsHeight,
        })
        .collect())
}

pub struct Before {
    display: String,
    device: Vec<u16>,
}

impl Before {
    pub fn of(display: &Display) -> Result<Self, DesktopError> {
        Ok(Self {
            display: display.name.clone(),
            device: device_name(display),
        })
    }

    pub fn is_of(&self, display: &Display) -> bool {
        self.display == display.name
    }

    pub fn change(&self, size: Size) -> Result<(), DesktopError> {
        let _dpi = DpiScope::enter();
        let mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            dmFields: DM_PELSWIDTH | DM_PELSHEIGHT,
            dmPelsWidth: size.width,
            dmPelsHeight: size.height,
            ..Default::default()
        };
        for flags in [CDS_TEST, 0] {
            // SAFETY: the name and the mode outlive the call; without CDS_UPDATEREGISTRY the saved mode stays.
            let answer = unsafe {
                ChangeDisplaySettingsExW(
                    self.device.as_ptr(),
                    &mode,
                    std::ptr::null_mut(),
                    flags,
                    std::ptr::null(),
                )
            };
            if answer != DISP_CHANGE_SUCCESSFUL {
                return Err(DesktopError::ActionFailed(format!(
                    "Windows did not accept {} x {} ({answer})",
                    size.width, size.height
                )));
            }
        }
        Ok(())
    }

    pub fn restore(&self) {
        // SAFETY: a null mode asks for the settings saved in the registry.
        unsafe {
            ChangeDisplaySettingsExW(
                self.device.as_ptr(),
                std::ptr::null(),
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
            )
        };
    }
}

pub fn cursor() -> Option<Cursor> {
    step_in();
    let _dpi = DpiScope::enter();
    let mut info = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: cbSize is set and the structure is live for the call.
    if unsafe { GetCursorInfo(&mut info) } == 0 {
        return None;
    }
    let shape = if info.flags & CURSOR_SHOWING == 0 {
        "none"
    } else {
        [
            (IDC_ARROW, "default"),
            (IDC_IBEAM, "text"),
            (IDC_HAND, "pointer"),
            (IDC_WAIT, "wait"),
            (IDC_APPSTARTING, "progress"),
            (IDC_CROSS, "crosshair"),
            (IDC_SIZEALL, "move"),
            (IDC_SIZENWSE, "nwse-resize"),
            (IDC_SIZENESW, "nesw-resize"),
            (IDC_SIZEWE, "ew-resize"),
            (IDC_SIZENS, "ns-resize"),
            (IDC_NO, "not-allowed"),
            (IDC_HELP, "help"),
        ]
        .into_iter()
        .find(|(id, _)| {
            // SAFETY: loads a shared system cursor by its predefined id; shared cursors are never freed.
            unsafe { LoadCursorW(std::ptr::null_mut(), *id) == info.hCursor }
        })
        .map_or("default", |(_, css)| css)
    };
    Some(Cursor {
        x: f64::from(info.ptScreenPos.x),
        y: f64::from(info.ptScreenPos.y),
        shape: shape.into(),
    })
}

pub fn protected_desktop() -> bool {
    // SAFETY: opens the desktop that receives input and closes it right away.
    unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desktop.is_null() {
            return true;
        }
        CloseDesktop(desktop);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_names_stop_at_the_terminator() {
        let mut units = [0u16; 32];
        for (slot, unit) in units.iter_mut().zip(r"\\.\DISPLAY1".encode_utf16()) {
            *slot = unit;
        }
        assert_eq!(wide_name(&units), r"\\.\DISPLAY1");
        assert_eq!(short_name(&wide_name(&units)), "DISPLAY1");
    }

    #[test]
    fn a_turned_screen_is_not_duplicated() {
        assert!(upright(DXGI_MODE_ROTATION_IDENTITY));
        assert!(upright(DXGI_MODE_ROTATION_UNSPECIFIED));
        assert!(!upright(DXGI_MODE_ROTATION(2)));
        assert!(!upright(DXGI_MODE_ROTATION(4)));
    }

    #[test]
    fn dib_rows_run_from_top_to_bottom() {
        let header = dib_header(1920, 1080);
        assert_eq!(header.biHeight, -1080);
        assert_eq!(header.biBitCount, 32);
    }

    #[test]
    fn this_machine_has_a_display_that_can_be_copied() {
        let Ok(found) = displays() else { return };
        if let Some(display) = found.first() {
            assert!(display.width > 0 && display.scale >= 1.0);
        }
    }
}
