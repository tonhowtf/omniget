use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;

pub const DISK_MARGIN: u64 = 128 << 20;
pub const FAT32_MAX: u64 = (4 << 30) - 1;
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
pub const HEADROOM: f64 = 1.10;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ItemCheck {
    pub url: String,
    pub title: Option<String>,
    pub estimated_bytes: Option<u64>,
    pub problem: Option<Problem>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    Unsupported,
    NeedsAuth,
    NotFound,
    AlreadyHave,
}

impl Problem {}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PreflightReport {
    pub total: usize,
    pub ready: usize,
    pub estimated_bytes: u64,
    pub available_bytes: Option<u64>,
    pub problems: Vec<ItemCheck>,
    pub verdict: Verdict,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Go,
    GoWithSkips,
    Stop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeInfo {
    pub free_bytes: u64,
    pub file_system: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VolumeProblem {
    InsufficientSpace { needed: u64, free: u64 },
    Fat32Limit { size: u64, file_system: String },
}

pub fn build_report(checks: Vec<ItemCheck>, available_bytes: Option<u64>) -> PreflightReport {
    let total = checks.len();
    let ready = checks.iter().filter(|c| c.problem.is_none()).count();

    let estimated_bytes: u64 = checks
        .iter()
        .filter(|c| c.problem.is_none())
        .filter_map(|c| c.estimated_bytes)
        .sum();

    let fits = match available_bytes {
        Some(free) => {
            let with_headroom = (estimated_bytes as f64 * HEADROOM) as u64;
            let with_margin = estimated_bytes.saturating_add(DISK_MARGIN);
            let required = if estimated_bytes == 0 {
                0
            } else {
                with_headroom.max(with_margin)
            };
            required <= free
        }
        None => true,
    };

    let verdict = if ready == 0 || !fits {
        Verdict::Stop
    } else if ready < total {
        Verdict::GoWithSkips
    } else {
        Verdict::Go
    };

    PreflightReport {
        total,
        ready,
        estimated_bytes,
        available_bytes,
        problems: checks.into_iter().filter(|c| c.problem.is_some()).collect(),
        verdict,
    }
}

pub fn is_fat32_fs(fs_name: &str) -> bool {
    let lower = fs_name.trim().to_ascii_lowercase();
    matches!(lower.as_str(), "fat32" | "msdos" | "vfat" | "fat")
}

pub fn check_volume_fit(vol: &VolumeInfo, file_bytes: u64) -> Result<(), VolumeProblem> {
    if file_bytes > FAT32_MAX && is_fat32_fs(&vol.file_system) {
        return Err(VolumeProblem::Fat32Limit {
            size: file_bytes,
            file_system: vol.file_system.clone(),
        });
    }
    let needed = file_bytes.saturating_add(DISK_MARGIN);
    if needed > vol.free_bytes {
        return Err(VolumeProblem::InsufficientSpace {
            needed,
            free: vol.free_bytes,
        });
    }
    Ok(())
}

pub fn free_on_apple(statvfs_free: u64, important: Option<u64>, is_local: bool) -> u64 {
    if !is_local {
        return statvfs_free;
    }
    match important {
        Some(v) if v > 0 => v.max(statvfs_free),
        _ => statvfs_free,
    }
}

pub fn volume_of(path: &Path) -> Option<VolumeInfo> {
    let base = if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    };
    let abs = std::path::absolute(base).ok()?;
    let dir = abs.ancestors().find(|p| p.is_dir())?;
    let statvfs_free = fs4::available_space(dir).ok()?;

    #[cfg(target_os = "macos")]
    {
        let (important, is_local, fs_name) = macos::query_volume(dir);
        let free_bytes = free_on_apple(statvfs_free, important, is_local);
        Some(VolumeInfo {
            free_bytes,
            file_system: fs_name,
        })
    }

    #[cfg(not(target_os = "macos"))]
    {
        Some(VolumeInfo {
            free_bytes: statvfs_free,
            file_system: String::new(),
        })
    }
}

pub fn available_space(path: &Path) -> Option<u64> {
    volume_of(path)
        .map(|v| v.free_bytes)
        .or_else(|| fs4::available_space(path).ok())
}

pub async fn probe_volume(path: PathBuf) -> Option<VolumeInfo> {
    bounded_blocking(move || volume_of(&path), PROBE_TIMEOUT)
        .await
        .flatten()
}

async fn bounded_blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
    limit: Duration,
) -> Option<T> {
    let started = Arc::new(OnceLock::new());
    let mut task = tokio::task::spawn_blocking({
        let started = Arc::clone(&started);
        move || {
            let _ = started.set(Instant::now());
            f()
        }
    });
    loop {
        let left = started
            .get()
            .map_or(limit, |t: &Instant| limit.saturating_sub(t.elapsed()));
        match tokio::time::timeout(left, &mut task).await {
            Ok(done) => return done.ok(),
            Err(_) if started.get().is_some_and(|t| t.elapsed() >= limit) => return None,
            Err(_) => {}
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::{c_char, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    type CFAllocatorRef = *const c_void;
    type CFTypeRef = *const c_void;
    type CFURLRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFErrorRef = *const c_void;
    type CFBooleanRef = *const c_void;
    type CFNumberRef = *const c_void;
    type CFIndex = isize;
    type Boolean = u8;

    const K_CF_NUMBER_SINT64_TYPE: CFIndex = 4;
    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFAllocatorDefault: CFAllocatorRef;
        static kCFURLVolumeAvailableCapacityForImportantUsageKey: CFStringRef;
        static kCFURLVolumeIsLocalKey: CFStringRef;
        static kCFURLVolumeLocalizedFormatDescriptionKey: CFStringRef;

        fn CFURLCreateFromFileSystemRepresentation(
            allocator: CFAllocatorRef,
            buffer: *const u8,
            buf_len: CFIndex,
            is_directory: Boolean,
        ) -> CFURLRef;
        fn CFURLCopyResourcePropertyForKey(
            url: CFURLRef,
            key: CFStringRef,
            property_value_type_ref_ptr: *mut CFTypeRef,
            error: *mut CFErrorRef,
        ) -> Boolean;
        fn CFNumberGetValue(
            number: CFNumberRef,
            the_type: CFIndex,
            value_ptr: *mut c_void,
        ) -> Boolean;
        fn CFBooleanGetValue(boolean: CFBooleanRef) -> Boolean;
        fn CFStringGetCString(
            the_string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: CFIndex,
            encoding: u32,
        ) -> Boolean;
        fn CFRelease(cf: CFTypeRef);
    }

    pub fn query_volume(dir: &Path) -> (Option<u64>, bool, String) {
        let bytes = dir.as_os_str().as_bytes();
        // SAFETY: `bytes` points to valid UTF-8/Unix path bytes for `bytes.len()`.
        let url = unsafe {
            CFURLCreateFromFileSystemRepresentation(
                kCFAllocatorDefault,
                bytes.as_ptr(),
                bytes.len() as CFIndex,
                1,
            )
        };
        if url.is_null() {
            return (None, false, String::new());
        }

        let important = copy_i64_prop(url, unsafe {
            kCFURLVolumeAvailableCapacityForImportantUsageKey
        })
        .and_then(|v| u64::try_from(v).ok());

        let is_local = copy_bool_prop(url, unsafe { kCFURLVolumeIsLocalKey }).unwrap_or(false);

        let fs_name = copy_string_prop(url, unsafe { kCFURLVolumeLocalizedFormatDescriptionKey })
            .unwrap_or_default();

        // SAFETY: `url` is a +1 retained CFURL returned by CFURLCreate*.
        unsafe { CFRelease(url) };

        let normalized_fs = normalize_macos_fs(&fs_name);
        (important, is_local, normalized_fs)
    }

    fn normalize_macos_fs(raw: &str) -> String {
        let lower = raw.to_ascii_lowercase();
        if lower.contains("ms-dos") || lower.contains("fat32") {
            "fat32".to_string()
        } else if lower.contains("exfat") {
            "exfat".to_string()
        } else if lower.contains("apfs") {
            "apfs".to_string()
        } else {
            raw.trim().to_string()
        }
    }

    fn copy_i64_prop(url: CFURLRef, key: CFStringRef) -> Option<i64> {
        let mut value: CFTypeRef = std::ptr::null();
        // SAFETY: `url` is a live CFURL and `key` is a CoreFoundation constant CFStringRef.
        let ok =
            unsafe { CFURLCopyResourcePropertyForKey(url, key, &mut value, std::ptr::null_mut()) };
        if ok == 0 || value.is_null() {
            return None;
        }
        let mut out: i64 = 0;
        // SAFETY: `value` is a retained CFNumber for this resource key; released right after.
        let converted = unsafe {
            CFNumberGetValue(
                value,
                K_CF_NUMBER_SINT64_TYPE,
                (&mut out as *mut i64).cast::<c_void>(),
            )
        };
        unsafe { CFRelease(value) };
        (converted != 0).then_some(out)
    }

    fn copy_bool_prop(url: CFURLRef, key: CFStringRef) -> Option<bool> {
        let mut value: CFTypeRef = std::ptr::null();
        // SAFETY: `url` is a live CFURL and `key` is a CoreFoundation constant CFStringRef.
        let ok =
            unsafe { CFURLCopyResourcePropertyForKey(url, key, &mut value, std::ptr::null_mut()) };
        if ok == 0 || value.is_null() {
            return None;
        }
        // SAFETY: `value` is a retained CFBoolean for this resource key; released right after.
        let b = unsafe { CFBooleanGetValue(value) != 0 };
        unsafe { CFRelease(value) };
        Some(b)
    }

    fn copy_string_prop(url: CFURLRef, key: CFStringRef) -> Option<String> {
        let mut value: CFTypeRef = std::ptr::null();
        // SAFETY: `url` is a live CFURL and `key` is a CoreFoundation constant CFStringRef.
        let ok =
            unsafe { CFURLCopyResourcePropertyForKey(url, key, &mut value, std::ptr::null_mut()) };
        if ok == 0 || value.is_null() {
            return None;
        }
        let mut buf = [0u8; 256];
        // SAFETY: `value` is a retained CFString; `buf` is valid writable memory of 256 bytes.
        let ok_str = unsafe {
            CFStringGetCString(
                value,
                buf.as_mut_ptr().cast::<c_char>(),
                buf.len() as CFIndex,
                K_CF_STRING_ENCODING_UTF8,
            )
        };
        unsafe { CFRelease(value) };
        if ok_str == 0 {
            return None;
        }
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        Some(String::from_utf8_lossy(&buf[..end]).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apple_free_space_uses_purgeable_only_on_local_volumes() {
        assert_eq!(free_on_apple(100, Some(500), true), 500);
        assert_eq!(free_on_apple(100, Some(0), true), 100);
        assert_eq!(free_on_apple(100, Some(500), false), 100);
    }

    #[test]
    fn volume_fit_checks_fat32_and_margin() {
        let fat = VolumeInfo {
            free_bytes: 10 << 30,
            file_system: "FAT32".into(),
        };
        assert_eq!(
            check_volume_fit(&fat, FAT32_MAX + 1),
            Err(VolumeProblem::Fat32Limit {
                size: FAT32_MAX + 1,
                file_system: "FAT32".into(),
            })
        );
        assert!(check_volume_fit(&fat, FAT32_MAX).is_ok());

        let tight = VolumeInfo {
            free_bytes: DISK_MARGIN + 100,
            file_system: "apfs".into(),
        };
        assert!(check_volume_fit(&tight, 100).is_ok());
        assert!(matches!(
            check_volume_fit(&tight, 101),
            Err(VolumeProblem::InsufficientSpace { .. })
        ));
    }

    #[tokio::test]
    async fn probe_volume_succeeds_on_temp_dir() {
        let dir = std::env::temp_dir();
        let vol = probe_volume(dir).await;
        assert!(vol.is_some());
        assert!(vol.unwrap().free_bytes > 0);
    }
}
