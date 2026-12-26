use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ,
    FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

use crate::core::access_rule::AccessRule;

const PLACE: &str = r"Global\OmniGetFullControlPresses";
const READERS: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GR;;;IU)";
const SIZE: usize = std::mem::size_of::<AtomicU64>();

struct Shared {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    _section: OwnedHandle,
}

// SAFETY: the view is only read and written as one atomic number.
unsafe impl Send for Shared {}
// SAFETY: as above.
unsafe impl Sync for Shared {}

impl Shared {
    fn make(place: &str) -> io::Result<Self> {
        let rule = AccessRule::new(READERS)?;
        // SAFETY: the name ends in a zero and the rule outlives the call.
        let section = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                &rule.attributes(),
                PAGE_READWRITE,
                0,
                SIZE as u32,
                wide(place).as_ptr(),
            )
        };
        Self::map(section, FILE_MAP_WRITE)
    }

    fn open(place: &str) -> io::Result<Self> {
        // SAFETY: the name ends in a zero.
        let section = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, wide(place).as_ptr()) };
        Self::map(section, FILE_MAP_READ)
    }

    fn map(section: *mut std::ffi::c_void, access: u32) -> io::Result<Self> {
        if section.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the section is open, owned from here on, and at least as long as the view.
        unsafe {
            let section = OwnedHandle::from_raw_handle(section);
            let view = MapViewOfFile(section.as_raw_handle(), access, 0, 0, SIZE);
            if view.Value.is_null() {
                return Err(io::Error::last_os_error());
            }
            Ok(Self {
                view,
                _section: section,
            })
        }
    }

    fn number(&self) -> &AtomicU64 {
        // SAFETY: a view starts aligned to a page, holds the number and lives as long as this value.
        unsafe { &*self.view.Value.cast::<AtomicU64>() }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: the view belongs to this value and is unmapped once.
        unsafe { UnmapViewOfFile(self.view) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

static SHOWN: OnceLock<Shared> = OnceLock::new();

pub fn clock() -> u64 {
    // SAFETY: takes nothing and only answers a number.
    unsafe { GetTickCount64() }.max(1)
}

pub fn show_presses() -> io::Result<()> {
    let _ = SHOWN.set(Shared::make(PLACE)?);
    Ok(())
}

pub fn press_shown(at: u64) {
    if let Some(shown) = SHOWN.get() {
        shown.number().store(at, Ordering::Relaxed);
    }
}

pub fn shown_press() -> u64 {
    Shared::open(PLACE).map_or(0, |shown| shown.number().load(Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_program_sees_the_last_press() {
        let place = format!(r"Local\omniget-presses-{}", std::process::id());
        assert!(Shared::open(&place).is_err());
        let mine = Shared::make(&place).unwrap();
        mine.number().store(41, Ordering::Relaxed);
        let theirs = Shared::open(&place).unwrap();
        assert_eq!(theirs.number().load(Ordering::Relaxed), 41);
        mine.number().store(42, Ordering::Relaxed);
        assert_eq!(theirs.number().load(Ordering::Relaxed), 42);
        drop((mine, theirs));
        assert!(Shared::open(&place).is_err());
    }
}
