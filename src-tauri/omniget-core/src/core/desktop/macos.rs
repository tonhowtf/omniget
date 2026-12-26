use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine as _;
use image::GenericImageView;
use xxhash_rust::xxh3::xxh3_64;

use super::refs::{format_ref, ElementLocator, SnapshotRegistry};
use super::types::{
    ActRequest, ActResult, ActionMode, AppInfo, DesktopAction, DesktopError, ElementNode,
    ImageFormat, PermissionsStatus, Rect, ScreenshotRequest, ScreenshotResult, SnapshotRequest,
    SnapshotResponse, WindowInfo,
};

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CF_NUMBER_SINT32: i32 = 3;
const K_CF_NUMBER_SINT64: i32 = 4;
const K_CF_NUMBER_FLOAT64: i32 = 6;
const K_AX_VALUE_CGPOINT: u32 = 1;
const K_AX_VALUE_CGSIZE: u32 = 2;
const K_AX_ERROR_SUCCESS: i32 = 0;
const K_CG_WINDOW_LIST_ON_SCREEN_ONLY: u32 = 1 << 0;
const K_CG_WINDOW_LIST_EXCLUDE_DESKTOP: u32 = 1 << 4;
const K_CG_HID_EVENT_TAP: u32 = 0;
const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
const K_CG_EVENT_RIGHT_MOUSE_DOWN: u32 = 3;
const K_CG_EVENT_RIGHT_MOUSE_UP: u32 = 4;
const K_CG_MOUSE_BUTTON_LEFT: u32 = 0;
const K_CG_MOUSE_BUTTON_RIGHT: u32 = 1;
const K_CG_MOUSE_EVENT_CLICK_STATE: u32 = 1;
const K_CG_SCROLL_EVENT_UNIT_PIXEL: u32 = 0;
const K_CG_EVENT_FLAG_SHIFT: u64 = 1 << 17;
const K_CG_EVENT_FLAG_CONTROL: u64 = 1 << 18;
const K_CG_EVENT_FLAG_ALTERNATE: u64 = 1 << 19;
const K_CG_EVENT_FLAG_COMMAND: u64 = 1 << 20;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[repr(C)]
struct CFArrayCallBacksOpaque([usize; 6]);

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFBooleanTrue: *const c_void;
    static kCFTypeArrayCallBacks: CFArrayCallBacksOpaque;
    fn CFRelease(cf: *const c_void);
    fn CFRetain(cf: *const c_void) -> *const c_void;
    fn CFGetTypeID(cf: *const c_void) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFStringCreateWithBytes(
        alloc: *const c_void,
        bytes: *const u8,
        num_bytes: isize,
        encoding: u32,
        is_external: u8,
    ) -> *const c_void;
    fn CFStringGetLength(s: *const c_void) -> isize;
    fn CFStringGetMaximumSizeForEncoding(len: isize, encoding: u32) -> isize;
    fn CFStringGetCString(s: *const c_void, buf: *mut u8, buf_size: isize, encoding: u32) -> u8;
    fn CFArrayCreate(
        alloc: *const c_void,
        values: *const *const c_void,
        num_values: isize,
        callbacks: *const CFArrayCallBacksOpaque,
    ) -> *const c_void;
    fn CFArrayGetCount(arr: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(arr: *const c_void, idx: isize) -> *const c_void;
    fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
    fn CFNumberGetValue(num: *const c_void, the_type: i32, value_ptr: *mut c_void) -> u8;
    fn CFBooleanGetValue(b: *const c_void) -> u8;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> *const c_void;
    fn CGRectMakeWithDictionaryRepresentation(dict: *const c_void, rect: *mut CGRect) -> bool;
    fn CGEventCreateKeyboardEvent(
        source: *const c_void,
        virtual_key: u16,
        key_down: bool,
    ) -> *const c_void;
    fn CGEventKeyboardSetUnicodeString(
        event: *const c_void,
        string_length: usize,
        unicode_string: *const u16,
    );
    fn CGEventSetFlags(event: *const c_void, flags: u64);
    fn CGEventCreateMouseEvent(
        source: *const c_void,
        mouse_type: u32,
        mouse_cursor_position: CGPoint,
        mouse_button: u32,
    ) -> *const c_void;
    fn CGEventSetIntegerValueField(event: *const c_void, field: u32, value: i64);
    fn CGEventCreateScrollWheelEvent(
        source: *const c_void,
        units: u32,
        wheel_count: u32,
        wheel1: i32,
        wheel2: i32,
    ) -> *const c_void;
    fn CGEventPostToPid(pid: i32, event: *const c_void);
    fn CGEventPost(tap: u32, event: *const c_void);
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXUIElementCreateSystemWide() -> *const c_void;
    fn AXUIElementCreateApplication(pid: i32) -> *const c_void;
    fn AXUIElementSetMessagingTimeout(element: *const c_void, timeout_in_seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(
        element: *const c_void,
        attribute: *const c_void,
        value: *mut *const c_void,
    ) -> i32;
    fn AXUIElementCopyMultipleAttributeValues(
        element: *const c_void,
        attributes: *const c_void,
        options: u32,
        values: *mut *const c_void,
    ) -> i32;
    fn AXUIElementSetAttributeValue(
        element: *const c_void,
        attribute: *const c_void,
        value: *const c_void,
    ) -> i32;
    fn AXUIElementCopyActionNames(element: *const c_void, names: *mut *const c_void) -> i32;
    fn AXUIElementPerformAction(element: *const c_void, action: *const c_void) -> i32;
    fn AXUIElementGetPid(element: *const c_void, pid: *mut i32) -> i32;
    fn AXValueGetTypeID() -> usize;
    fn AXValueGetValue(value: *const c_void, the_type: u32, value_ptr: *mut c_void) -> bool;
}

struct CfOwned(*const c_void);

impl CfOwned {
    fn from_create(ptr: *const c_void) -> Option<Self> {
        (!ptr.is_null()).then_some(Self(ptr))
    }

    fn from_borrowed(ptr: *const c_void) -> Option<Self> {
        if ptr.is_null() {
            return None;
        }
        // SAFETY: ptr is a valid non-null CoreFoundation object whose refcount is incremented before wrapping.
        unsafe { CFRetain(ptr) };
        Some(Self(ptr))
    }

    fn as_ptr(&self) -> *const c_void {
        self.0
    }
}

impl Drop for CfOwned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: CfOwned exclusively owns one retain count on self.0.
            unsafe { CFRelease(self.0) };
        }
    }
}

fn cf_string(s: &str) -> Option<CfOwned> {
    // SAFETY: s.as_ptr() is valid UTF-8 for s.len() bytes; CoreFoundation copies bytes immediately.
    let ptr = unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            s.as_ptr(),
            s.len() as isize,
            K_CF_STRING_ENCODING_UTF8,
            0,
        )
    };
    CfOwned::from_create(ptr)
}

fn cf_to_string(ptr: *const c_void) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: ptr is non-null; we verify CFStringGetTypeID before calling CFString APIs.
    unsafe {
        if CFGetTypeID(ptr) != CFStringGetTypeID() {
            return None;
        }
        let len = CFStringGetLength(ptr);
        let max = CFStringGetMaximumSizeForEncoding(len, K_CF_STRING_ENCODING_UTF8) + 1;
        if max <= 0 || max > 1_048_576 {
            return None;
        }
        let mut buf = vec![0u8; max as usize];
        if CFStringGetCString(ptr, buf.as_mut_ptr(), max, K_CF_STRING_ENCODING_UTF8) == 0 {
            return None;
        }
        let nul = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        Some(String::from_utf8_lossy(&buf[..nul]).into_owned())
    }
}

fn cf_to_i64(ptr: *const c_void) -> Option<i64> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: ptr is non-null; we verify CFNumberGetTypeID before reading an i64.
    unsafe {
        if CFGetTypeID(ptr) != CFNumberGetTypeID() {
            return None;
        }
        let mut out: i64 = 0;
        if CFNumberGetValue(
            ptr,
            K_CF_NUMBER_SINT64,
            (&mut out as *mut i64).cast::<c_void>(),
        ) != 0
        {
            return Some(out);
        }
        let mut out32: i32 = 0;
        if CFNumberGetValue(
            ptr,
            K_CF_NUMBER_SINT32,
            (&mut out32 as *mut i32).cast::<c_void>(),
        ) != 0
        {
            return Some(out32 as i64);
        }
        let mut outf: f64 = 0.0;
        if CFNumberGetValue(
            ptr,
            K_CF_NUMBER_FLOAT64,
            (&mut outf as *mut f64).cast::<c_void>(),
        ) != 0
        {
            return Some(outf as i64);
        }
        None
    }
}

fn cf_to_bool(ptr: *const c_void) -> Option<bool> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: ptr is non-null; we verify CFBooleanGetTypeID before calling CFBooleanGetValue.
    unsafe {
        if CFGetTypeID(ptr) == CFBooleanGetTypeID() {
            return Some(CFBooleanGetValue(ptr) != 0);
        }
        cf_to_i64(ptr).map(|v| v != 0)
    }
}

struct ImmortalCf(*const c_void);

// SAFETY: immutable CoreFoundation CFStrings and CFArrays of immutable CFStrings are thread-safe
// and live for the entire process lifetime without release.
unsafe impl Send for ImmortalCf {}
unsafe impl Sync for ImmortalCf {}

struct StaticCf {
    cg_window_layer: ImmortalCf,
    cg_window_number: ImmortalCf,
    cg_window_owner_pid: ImmortalCf,
    cg_window_owner_name: ImmortalCf,
    cg_window_name: ImmortalCf,
    cg_window_is_onscreen: ImmortalCf,
    cg_window_bounds: ImmortalCf,
    ax_role: ImmortalCf,
    ax_subrole: ImmortalCf,
    ax_title: ImmortalCf,
    ax_description: ImmortalCf,
    ax_value: ImmortalCf,
    ax_enabled: ImmortalCf,
    ax_focused: ImmortalCf,
    ax_position: ImmortalCf,
    ax_size: ImmortalCf,
    ax_children: ImmortalCf,
    ax_windows: ImmortalCf,
    ax_focused_app: ImmortalCf,
    ax_frontmost: ImmortalCf,
    ax_batch_attrs: ImmortalCf,
}

fn make_immortal_cf_string(s: &str) -> ImmortalCf {
    // SAFETY: static ASCII attribute names copied into an immortal CoreFoundation string.
    let ptr = unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            s.as_ptr(),
            s.len() as isize,
            K_CF_STRING_ENCODING_UTF8,
            0,
        )
    };
    ImmortalCf(ptr)
}

fn static_cf() -> &'static StaticCf {
    static KEYS: OnceLock<StaticCf> = OnceLock::new();
    KEYS.get_or_init(|| {
        let ax_role = make_immortal_cf_string("AXRole");
        let ax_subrole = make_immortal_cf_string("AXSubrole");
        let ax_title = make_immortal_cf_string("AXTitle");
        let ax_description = make_immortal_cf_string("AXDescription");
        let ax_value = make_immortal_cf_string("AXValue");
        let ax_enabled = make_immortal_cf_string("AXEnabled");
        let ax_focused = make_immortal_cf_string("AXFocused");
        let ax_position = make_immortal_cf_string("AXPosition");
        let ax_size = make_immortal_cf_string("AXSize");
        let batch_ptrs = [
            ax_role.0,
            ax_subrole.0,
            ax_title.0,
            ax_description.0,
            ax_enabled.0,
            ax_focused.0,
            ax_position.0,
            ax_size.0,
        ];
        // SAFETY: batch_ptrs holds valid non-null CFStringRefs; CFArrayCreate retains each entry.
        let batch_arr = unsafe {
            CFArrayCreate(
                std::ptr::null(),
                batch_ptrs.as_ptr(),
                batch_ptrs.len() as isize,
                &kCFTypeArrayCallBacks,
            )
        };
        StaticCf {
            cg_window_layer: make_immortal_cf_string("kCGWindowLayer"),
            cg_window_number: make_immortal_cf_string("kCGWindowNumber"),
            cg_window_owner_pid: make_immortal_cf_string("kCGWindowOwnerPID"),
            cg_window_owner_name: make_immortal_cf_string("kCGWindowOwnerName"),
            cg_window_name: make_immortal_cf_string("kCGWindowName"),
            cg_window_is_onscreen: make_immortal_cf_string("kCGWindowIsOnscreen"),
            cg_window_bounds: make_immortal_cf_string("kCGWindowBounds"),
            ax_role,
            ax_subrole,
            ax_title,
            ax_description,
            ax_value,
            ax_enabled,
            ax_focused,
            ax_position,
            ax_size,
            ax_children: make_immortal_cf_string("AXChildren"),
            ax_windows: make_immortal_cf_string("AXWindows"),
            ax_focused_app: make_immortal_cf_string("AXFocusedApplication"),
            ax_frontmost: make_immortal_cf_string("AXFrontmost"),
            ax_batch_attrs: ImmortalCf(batch_arr),
        }
    })
}

static AX_TRUSTED_CACHE: OnceLock<Mutex<(Instant, bool)>> = OnceLock::new();

fn ax_trusted_cached() -> bool {
    if let Some(lock) = AX_TRUSTED_CACHE.get() {
        let g = lock.lock().unwrap_or_else(|e| e.into_inner());
        if g.0.elapsed() < Duration::from_secs(3) {
            return g.1;
        }
    }
    // SAFETY: read-only macOS trust check.
    let trusted = unsafe { AXIsProcessTrusted() };
    let lock = AX_TRUSTED_CACHE.get_or_init(|| Mutex::new((Instant::now(), trusted)));
    let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
    *g = (Instant::now(), trusted);
    trusted
}

fn dict_get_cf(dict: *const c_void, key: &ImmortalCf) -> *const c_void {
    if key.0.is_null() {
        return std::ptr::null();
    }
    // SAFETY: dict is a valid CFDictionary and key.0 is an immortal CFString.
    unsafe { CFDictionaryGetValue(dict, key.0) }
}

fn ax_copy_attr_cf(el: *const c_void, key: &ImmortalCf) -> Option<CfOwned> {
    if key.0.is_null() {
        return None;
    }
    let mut val: *const c_void = std::ptr::null();
    // SAFETY: el is a valid AXUIElementRef and key.0 is an immortal CFString; val receives an owned +1 reference.
    let err = unsafe { AXUIElementCopyAttributeValue(el, key.0, &mut val) };
    if err != K_AX_ERROR_SUCCESS {
        return None;
    }
    CfOwned::from_create(val)
}

fn ax_string_attr_cf(el: *const c_void, key: &ImmortalCf) -> Option<String> {
    let v = ax_copy_attr_cf(el, key)?;
    cf_to_string(v.as_ptr())
}

fn ax_value_to_rect(pos_ptr: *const c_void, size_ptr: *const c_void) -> Option<Rect> {
    if pos_ptr.is_null() || size_ptr.is_null() {
        return None;
    }
    let mut pt = CGPoint::default();
    let mut sz = CGSize::default();
    // SAFETY: we verify AXValueGetTypeID before extracting CGPoint/CGSize into matching repr(C) structs.
    unsafe {
        let ax_ty = AXValueGetTypeID();
        if CFGetTypeID(pos_ptr) != ax_ty || CFGetTypeID(size_ptr) != ax_ty {
            return None;
        }
        if !AXValueGetValue(
            pos_ptr,
            K_AX_VALUE_CGPOINT,
            (&mut pt as *mut CGPoint).cast::<c_void>(),
        ) {
            return None;
        }
        if !AXValueGetValue(
            size_ptr,
            K_AX_VALUE_CGSIZE,
            (&mut sz as *mut CGSize).cast::<c_void>(),
        ) {
            return None;
        }
    }
    if !pt.x.is_finite() || !pt.y.is_finite() || !sz.width.is_finite() || !sz.height.is_finite() {
        return None;
    }
    Some(Rect {
        x: pt.x,
        y: pt.y,
        w: sz.width,
        h: sz.height,
    })
}

fn ax_bounds(el: *const c_void) -> Option<Rect> {
    let cf = static_cf();
    let pos_v = ax_copy_attr_cf(el, &cf.ax_position)?;
    let size_v = ax_copy_attr_cf(el, &cf.ax_size)?;
    ax_value_to_rect(pos_v.as_ptr(), size_v.as_ptr())
}

struct BatchNodeAttrs {
    role: String,
    subrole: Option<String>,
    title: Option<String>,
    description: Option<String>,
    enabled: bool,
    focused: bool,
    bounds: Option<Rect>,
}

fn ax_read_batch_attrs(el: *const c_void) -> BatchNodeAttrs {
    let cf = static_cf();
    if !cf.ax_batch_attrs.0.is_null() {
        let mut vals_ptr: *const c_void = std::ptr::null();
        // SAFETY: el is a valid AXUIElementRef and ax_batch_attrs is an immortal CFArray of 8 CFStrings.
        let err = unsafe {
            AXUIElementCopyMultipleAttributeValues(el, cf.ax_batch_attrs.0, 0, &mut vals_ptr)
        };
        if err == K_AX_ERROR_SUCCESS {
            if let Some(arr) = CfOwned::from_create(vals_ptr) {
                // SAFETY: arr is verified as CFArray with length >= 8 before indexing.
                unsafe {
                    if CFGetTypeID(arr.as_ptr()) == CFArrayGetTypeID()
                        && CFArrayGetCount(arr.as_ptr()) >= 8
                    {
                        let p0 = CFArrayGetValueAtIndex(arr.as_ptr(), 0);
                        let p1 = CFArrayGetValueAtIndex(arr.as_ptr(), 1);
                        let p2 = CFArrayGetValueAtIndex(arr.as_ptr(), 2);
                        let p3 = CFArrayGetValueAtIndex(arr.as_ptr(), 3);
                        let p4 = CFArrayGetValueAtIndex(arr.as_ptr(), 4);
                        let p5 = CFArrayGetValueAtIndex(arr.as_ptr(), 5);
                        let p6 = CFArrayGetValueAtIndex(arr.as_ptr(), 6);
                        let p7 = CFArrayGetValueAtIndex(arr.as_ptr(), 7);
                        return BatchNodeAttrs {
                            role: cf_to_string(p0).unwrap_or_else(|| "AXUnknown".into()),
                            subrole: cf_to_string(p1),
                            title: trim_text(cf_to_string(p2), 120),
                            description: trim_text(cf_to_string(p3), 120),
                            enabled: cf_to_bool(p4).unwrap_or(true),
                            focused: cf_to_bool(p5).unwrap_or(false),
                            bounds: ax_value_to_rect(p6, p7),
                        };
                    }
                }
            }
        }
    }
    BatchNodeAttrs {
        role: ax_string_attr_cf(el, &cf.ax_role).unwrap_or_else(|| "AXUnknown".into()),
        subrole: ax_string_attr_cf(el, &cf.ax_subrole),
        title: trim_text(ax_string_attr_cf(el, &cf.ax_title), 120),
        description: trim_text(ax_string_attr_cf(el, &cf.ax_description), 120),
        enabled: ax_copy_attr_cf(el, &cf.ax_enabled)
            .and_then(|v| cf_to_bool(v.as_ptr()))
            .unwrap_or(true),
        focused: ax_copy_attr_cf(el, &cf.ax_focused)
            .and_then(|v| cf_to_bool(v.as_ptr()))
            .unwrap_or(false),
        bounds: ax_bounds(el),
    }
}

fn is_passive_container_role(role: &str) -> bool {
    matches!(
        role,
        "AXGroup"
            | "AXScrollArea"
            | "AXSplitGroup"
            | "AXLayoutArea"
            | "AXToolbar"
            | "AXStaticText"
            | "AXImage"
            | "AXGenericElement"
            | "AXWebArea"
            | "AXWindow"
            | "AXApplication"
            | "AXList"
            | "AXTable"
            | "AXOutline"
            | "AXRow"
            | "AXColumn"
            | "AXCell"
            | "AXSplitter"
            | "AXScrollBar"
            | "AXSheet"
            | "AXDrawer"
    )
}

fn role_may_have_value(role: &str) -> bool {
    matches!(
        role,
        "AXTextField"
            | "AXTextArea"
            | "AXSearchField"
            | "AXComboBox"
            | "AXCheckBox"
            | "AXRadioButton"
            | "AXSlider"
            | "AXPopUpButton"
            | "AXStaticText"
            | "AXIncrementor"
            | "AXProgressIndicator"
            | "AXValueIndicator"
    )
}

fn ax_actions(el: *const c_void) -> Vec<String> {
    let mut names: *const c_void = std::ptr::null();
    // SAFETY: el is a valid AXUIElementRef; names receives an owned CFArray on success.
    let err = unsafe { AXUIElementCopyActionNames(el, &mut names) };
    if err != K_AX_ERROR_SUCCESS {
        return Vec::new();
    }
    let Some(arr) = CfOwned::from_create(names) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // SAFETY: arr is checked as CFArray before indexing within bounds.
    unsafe {
        if CFGetTypeID(arr.as_ptr()) != CFArrayGetTypeID() {
            return out;
        }
        let n = CFArrayGetCount(arr.as_ptr()).min(32);
        for i in 0..n {
            if let Some(s) = cf_to_string(CFArrayGetValueAtIndex(arr.as_ptr(), i)) {
                out.push(s);
            }
        }
    }
    out
}

fn ax_children(el: *const c_void) -> Vec<CfOwned> {
    let Some(arr) = ax_copy_attr_cf(el, &static_cf().ax_children) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // SAFETY: arr is checked as CFArray; each borrowed element is retained via CfOwned::from_borrowed.
    unsafe {
        if CFGetTypeID(arr.as_ptr()) != CFArrayGetTypeID() {
            return out;
        }
        let n = CFArrayGetCount(arr.as_ptr()).min(256);
        for i in 0..n {
            if let Some(child) = CfOwned::from_borrowed(CFArrayGetValueAtIndex(arr.as_ptr(), i)) {
                out.push(child);
            }
        }
    }
    out
}

fn frontmost_pid() -> Option<u32> {
    if !ax_trusted_cached() {
        return None;
    }
    // SAFETY: AXUIElementCreateSystemWide returns an owned +1 AXUIElementRef.
    let sys = CfOwned::from_create(unsafe { AXUIElementCreateSystemWide() })?;
    // SAFETY: cap system-wide AX IPC timeout so WindowServer hiccups never stall list_windows.
    unsafe {
        AXUIElementSetMessagingTimeout(sys.as_ptr(), 0.08);
    }
    let focused = ax_copy_attr_cf(sys.as_ptr(), &static_cf().ax_focused_app)?;
    let mut pid: i32 = 0;
    // SAFETY: focused is a valid AXUIElementRef.
    let err = unsafe { AXUIElementGetPid(focused.as_ptr(), &mut pid) };
    if err == K_AX_ERROR_SUCCESS && pid > 0 {
        Some(pid as u32)
    } else {
        None
    }
}

pub fn permissions() -> PermissionsStatus {
    // SAFETY: read-only macOS permission check functions with no preconditions.
    let ax = unsafe { AXIsProcessTrusted() };
    let lock = AX_TRUSTED_CACHE.get_or_init(|| Mutex::new((Instant::now(), ax)));
    {
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        *g = (Instant::now(), ax);
    }
    // SAFETY: read-only macOS Screen Recording check function.
    let sr = unsafe { CGPreflightScreenCaptureAccess() };
    let mut guide = Vec::new();
    if !ax {
        guide.push("System Settings > Privacy & Security > Accessibility: enable OmniGet".into());
    }
    if !sr {
        guide.push(
            "System Settings > Privacy & Security > Screen & System Audio Recording: enable OmniGet"
                .into(),
        );
    }
    PermissionsStatus {
        os: "macos".into(),
        accessibility: ax,
        screen_recording: sr,
        guide,
    }
}

pub fn list_windows() -> Result<Vec<WindowInfo>, DesktopError> {
    let cf = static_cf();
    // SAFETY: CGWindowListCopyWindowInfo returns an owned CFArray of CFDictionary window entries.
    let arr_ptr = unsafe {
        CGWindowListCopyWindowInfo(
            K_CG_WINDOW_LIST_ON_SCREEN_ONLY | K_CG_WINDOW_LIST_EXCLUDE_DESKTOP,
            0,
        )
    };
    let arr = CfOwned::from_create(arr_ptr).ok_or_else(|| {
        DesktopError::CaptureFailed("CGWindowListCopyWindowInfo returned null".into())
    })?;
    let mut focused_pid = frontmost_pid();
    let mut windows = Vec::new();
    // SAFETY: arr is verified as CFArray and each item as CFDictionary before reading keys.
    unsafe {
        if CFGetTypeID(arr.as_ptr()) != CFArrayGetTypeID() {
            return Ok(windows);
        }
        let n = CFArrayGetCount(arr.as_ptr());
        for i in 0..n {
            let item = CFArrayGetValueAtIndex(arr.as_ptr(), i);
            if item.is_null() || CFGetTypeID(item) != CFDictionaryGetTypeID() {
                continue;
            }
            let layer = cf_to_i64(dict_get_cf(item, &cf.cg_window_layer)).unwrap_or(-1);
            if layer != 0 {
                continue;
            }
            let id = cf_to_i64(dict_get_cf(item, &cf.cg_window_number)).unwrap_or(0);
            let pid = cf_to_i64(dict_get_cf(item, &cf.cg_window_owner_pid)).unwrap_or(0);
            if id <= 0 || pid <= 0 {
                continue;
            }
            let app = cf_to_string(dict_get_cf(item, &cf.cg_window_owner_name)).unwrap_or_default();
            let title = cf_to_string(dict_get_cf(item, &cf.cg_window_name)).unwrap_or_default();
            let on_screen =
                cf_to_bool(dict_get_cf(item, &cf.cg_window_is_onscreen)).unwrap_or(true);
            let bounds_dict = dict_get_cf(item, &cf.cg_window_bounds);
            let mut cg_rect = CGRect::default();
            if bounds_dict.is_null()
                || !CGRectMakeWithDictionaryRepresentation(bounds_dict, &mut cg_rect)
            {
                continue;
            }
            if cg_rect.size.width < 20.0 || cg_rect.size.height < 20.0 {
                continue;
            }
            let pid_u32 = pid as u32;
            if focused_pid.is_none() && on_screen {
                focused_pid = Some(pid_u32);
            }
            windows.push(WindowInfo {
                id: id as u64,
                pid: pid_u32,
                app,
                title,
                bounds: Rect {
                    x: cg_rect.origin.x,
                    y: cg_rect.origin.y,
                    w: cg_rect.size.width,
                    h: cg_rect.size.height,
                },
                on_screen,
                focused: focused_pid == Some(pid_u32),
            });
        }
    }
    Ok(windows)
}

pub fn list_apps() -> Result<Vec<AppInfo>, DesktopError> {
    let windows = list_windows()?;
    let mut by_pid: HashMap<u32, AppInfo> = HashMap::new();
    for w in windows {
        let entry = by_pid.entry(w.pid).or_insert_with(|| AppInfo {
            pid: w.pid,
            name: w.app.clone(),
            bundle_id: None,
            frontmost: w.focused,
            windows: 0,
        });
        entry.frontmost |= w.focused;
        entry.windows += 1;
    }
    let mut apps: Vec<AppInfo> = by_pid.into_values().collect();
    apps.sort_by(|a, b| {
        b.frontmost
            .cmp(&a.frontmost)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(apps)
}

fn require_ax_permission() -> Result<(), DesktopError> {
    // SAFETY: read-only macOS trust check.
    if !unsafe { AXIsProcessTrusted() } {
        return Err(DesktopError::PermissionDenied(
            "macOS Accessibility permission is required for OmniGet".into(),
        ));
    }
    Ok(())
}

fn resolve_target_app(
    app_name: Option<&str>,
    pid: Option<u32>,
    window_id: Option<u64>,
) -> Result<(u32, String, Option<WindowInfo>), DesktopError> {
    let windows = list_windows()?;
    if let Some(wid) = window_id {
        let w = windows
            .into_iter()
            .find(|w| w.id == wid)
            .ok_or_else(|| DesktopError::WindowNotFound(format!("window {wid} not found")))?;
        return Ok((w.pid, w.app.clone(), Some(w)));
    }
    if let Some(p) = pid {
        let w = windows.into_iter().find(|w| w.pid == p);
        let name = w
            .as_ref()
            .map(|x| x.app.clone())
            .unwrap_or_else(|| format!("pid:{p}"));
        return Ok((p, name, w));
    }
    if let Some(name) = app_name.map(str::trim).filter(|s| !s.is_empty()) {
        let exact = windows
            .iter()
            .find(|w| w.app.eq_ignore_ascii_case(name))
            .cloned();
        if let Some(w) = exact {
            return Ok((w.pid, w.app.clone(), Some(w)));
        }
        let needle = name.to_ascii_lowercase();
        let loose = windows
            .iter()
            .find(|w| w.app.to_ascii_lowercase().contains(&needle))
            .cloned();
        if let Some(w) = loose {
            return Ok((w.pid, w.app.clone(), Some(w)));
        }
        return Err(DesktopError::AppNotFound(format!(
            "no running GUI app matches {name:?}"
        )));
    }
    if let Some(fp) = frontmost_pid() {
        let w = windows.into_iter().find(|w| w.pid == fp);
        let name = w
            .as_ref()
            .map(|x| x.app.clone())
            .unwrap_or_else(|| format!("pid:{fp}"));
        return Ok((fp, name, w));
    }
    windows
        .into_iter()
        .next()
        .map(|w| (w.pid, w.app.clone(), Some(w)))
        .ok_or_else(|| DesktopError::AppNotFound("no visible GUI window found".into()))
}

fn ax_app_element(pid: u32) -> Result<CfOwned, DesktopError> {
    // SAFETY: AXUIElementCreateApplication returns an owned +1 AXUIElementRef.
    let el = CfOwned::from_create(unsafe { AXUIElementCreateApplication(pid as i32) })
        .ok_or_else(|| DesktopError::AppNotFound(format!("cannot open AX app pid {pid}")))?;
    // SAFETY: cap IPC timeout so an unresponsive target app never blocks OmniGet.
    unsafe {
        AXUIElementSetMessagingTimeout(el.as_ptr(), 0.5);
    }
    Ok(el)
}

fn ax_windows_of(app_el: *const c_void) -> Vec<CfOwned> {
    let Some(arr) = ax_copy_attr_cf(app_el, &static_cf().ax_windows) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // SAFETY: arr is verified as CFArray; each element is retained via CfOwned::from_borrowed.
    unsafe {
        if CFGetTypeID(arr.as_ptr()) != CFArrayGetTypeID() {
            return out;
        }
        let n = CFArrayGetCount(arr.as_ptr()).min(32);
        for i in 0..n {
            if let Some(w) = CfOwned::from_borrowed(CFArrayGetValueAtIndex(arr.as_ptr(), i)) {
                out.push(w);
            }
        }
    }
    out
}

fn is_interactive_role(role: &str, actions: &[String]) -> bool {
    if actions.iter().any(|a| {
        matches!(
            a.as_str(),
            "AXPress" | "AXConfirm" | "AXIncrement" | "AXDecrement" | "AXShowMenu" | "AXOpen"
        )
    }) {
        return true;
    }
    matches!(
        role,
        "AXButton"
            | "AXTextField"
            | "AXTextArea"
            | "AXSecureTextField"
            | "AXSearchField"
            | "AXCheckBox"
            | "AXRadioButton"
            | "AXPopUpButton"
            | "AXComboBox"
            | "AXMenuItem"
            | "AXMenuButton"
            | "AXLink"
            | "AXTab"
            | "AXSlider"
            | "AXDisclosureTriangle"
            | "AXSegmentedControl"
            | "AXIncrementor"
    )
}

fn trim_text(s: Option<String>, cap: usize) -> Option<String> {
    let raw = s?;
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    if t.chars().count() <= cap {
        Some(t.to_string())
    } else {
        let cut: String = t.chars().take(cap).collect();
        Some(format!("{cut}…"))
    }
}

pub fn snapshot(
    req: &SnapshotRequest,
    reg: &SnapshotRegistry,
) -> Result<SnapshotResponse, DesktopError> {
    require_ax_permission()?;
    let start = Instant::now();
    let (pid, app_name, matched_win) =
        resolve_target_app(req.app.as_deref(), req.pid, req.window_id)?;
    let app_el = ax_app_element(pid)?;
    let ax_wins = ax_windows_of(app_el.as_ptr());

    let cf = static_cf();
    let (win_idx, root_el, win_title, win_bounds) = if let Some((idx, w)) = ax_wins
        .iter()
        .enumerate()
        .find(|(_, w)| {
            matched_win.as_ref().is_some_and(|mw| {
                !mw.title.is_empty()
                    && ax_string_attr_cf(w.as_ptr(), &cf.ax_title).as_deref()
                        == Some(mw.title.as_str())
            })
        })
        .or_else(|| ax_wins.first().map(|w| (0, w)))
    {
        let title = ax_string_attr_cf(w.as_ptr(), &cf.ax_title)
            .or_else(|| matched_win.as_ref().map(|m| m.title.clone()));
        let bounds = ax_bounds(w.as_ptr()).or_else(|| matched_win.as_ref().map(|m| m.bounds));
        let owned = CfOwned::from_borrowed(w.as_ptr())
            .ok_or_else(|| DesktopError::ActionFailed("failed to retain root AX window".into()))?;
        (idx, owned, title, bounds)
    } else {
        let owned = CfOwned::from_borrowed(app_el.as_ptr())
            .ok_or_else(|| DesktopError::ActionFailed("failed to retain root AX app".into()))?;
        (
            0,
            owned,
            matched_win.as_ref().map(|m| m.title.clone()),
            matched_win.as_ref().map(|m| m.bounds),
        )
    };

    let max_depth = req.max_depth.clamp(1, 16);
    let max_nodes = req.max_nodes.clamp(1, 400);
    let query_lower = req
        .query
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let deadline = Instant::now() + Duration::from_secs(2);

    let mut queue: VecDeque<(CfOwned, Vec<usize>, u8)> = VecDeque::new();
    queue.push_back((root_el, Vec::new(), 0));
    let mut locators = Vec::new();
    let mut raw_nodes = Vec::new();
    let mut total_scanned = 0usize;
    let mut truncated = false;

    while let Some((el, path, depth)) = queue.pop_front() {
        if Instant::now() > deadline || total_scanned >= 2500 {
            truncated = true;
            break;
        }
        total_scanned += 1;

        if depth > 0 {
            let batch = ax_read_batch_attrs(el.as_ptr());
            let is_secret = batch.role == "AXSecureTextField"
                || batch.subrole.as_deref() == Some("AXSecureTextField");

            let skip_passive = req.interactive_only && is_passive_container_role(&batch.role);
            if !skip_passive {
                let actions = ax_actions(el.as_ptr());
                let keep_interactive =
                    !req.interactive_only || is_interactive_role(&batch.role, &actions);
                if keep_interactive {
                    let value = if is_secret {
                        Some("[redacted]".into())
                    } else if !req.interactive_only || role_may_have_value(&batch.role) {
                        trim_text(ax_string_attr_cf(el.as_ptr(), &cf.ax_value), 160)
                    } else {
                        None
                    };
                    let keep_query = query_lower.as_deref().is_none_or(|q| {
                        batch.role.to_ascii_lowercase().contains(q)
                            || batch
                                .title
                                .as_deref()
                                .is_some_and(|t| t.to_ascii_lowercase().contains(q))
                            || batch
                                .description
                                .as_deref()
                                .is_some_and(|d| d.to_ascii_lowercase().contains(q))
                            || (!is_secret
                                && value
                                    .as_deref()
                                    .is_some_and(|v| v.to_ascii_lowercase().contains(q)))
                    });
                    if keep_query {
                        if raw_nodes.len() >= max_nodes {
                            truncated = true;
                            break;
                        }
                        locators.push(ElementLocator {
                            pid,
                            window_index: win_idx,
                            window_id: matched_win.as_ref().map(|m| m.id),
                            path: path.clone(),
                            role: batch.role.clone(),
                            title: batch.title.clone(),
                            bounds: batch.bounds,
                            actions: actions.clone(),
                        });
                        raw_nodes.push(ElementNode {
                            ref_id: String::new(),
                            role: batch.role,
                            title: batch.title,
                            value,
                            description: batch.description,
                            enabled: batch.enabled,
                            focused: batch.focused,
                            actions,
                            bounds: batch.bounds,
                            depth,
                        });
                    }
                }
            }
        }

        if depth < max_depth {
            for (idx, child) in ax_children(el.as_ptr()).into_iter().enumerate() {
                let mut child_path = path.clone();
                child_path.push(idx);
                queue.push_back((child, child_path, depth + 1));
            }
        }
    }

    let snapshot_id = reg.insert(locators);
    for (idx, node) in raw_nodes.iter_mut().enumerate() {
        node.ref_id = format_ref(&snapshot_id, idx);
    }

    Ok(SnapshotResponse {
        snapshot_id,
        app: app_name,
        pid,
        window_id: matched_win.as_ref().map(|m| m.id),
        window_title: win_title,
        bounds: win_bounds,
        elements: raw_nodes,
        total_scanned,
        truncated,
        elapsed_ms: start.elapsed().as_millis() as u64,
        untrusted: true,
    })
}

fn relocalize_ax(loc: &ElementLocator) -> Result<(CfOwned, CfOwned), DesktopError> {
    let app_el = ax_app_element(loc.pid)?;
    let wins = ax_windows_of(app_el.as_ptr());
    let mut current = if let Some(w) = wins.get(loc.window_index) {
        CfOwned::from_borrowed(w.as_ptr())
    } else if let Some(w) = wins.first() {
        CfOwned::from_borrowed(w.as_ptr())
    } else {
        CfOwned::from_borrowed(app_el.as_ptr())
    }
    .ok_or_else(|| DesktopError::ActionFailed("failed to retain AX target window".into()))?;
    for &idx in &loc.path {
        let children = ax_children(current.as_ptr());
        let Some(next) = children.into_iter().nth(idx) else {
            return Err(DesktopError::StaleRef(
                "UI hierarchy changed since snapshot".into(),
            ));
        };
        current = next;
    }
    let role = ax_string_attr_cf(current.as_ptr(), &static_cf().ax_role).unwrap_or_default();
    if !loc.role.is_empty() && !role.is_empty() && role != loc.role {
        return Err(DesktopError::StaleRef(format!(
            "element role changed from {} to {}",
            loc.role, role
        )));
    }
    Ok((app_el, current))
}

fn perform_ax_action(el: *const c_void, action: &str) -> bool {
    let Some(a) = cf_string(action) else {
        return false;
    };
    // SAFETY: el is a valid AXUIElementRef and a is a valid CFString.
    unsafe { AXUIElementPerformAction(el, a.as_ptr()) == K_AX_ERROR_SUCCESS }
}

fn set_ax_string_cf(el: *const c_void, key: &ImmortalCf, text: &str) -> bool {
    if key.0.is_null() {
        return false;
    }
    let Some(v) = cf_string(text) else {
        return false;
    };
    // SAFETY: el is a valid AXUIElementRef, key.0 is an immortal CFString, and v is a valid CFString.
    unsafe { AXUIElementSetAttributeValue(el, key.0, v.as_ptr()) == K_AX_ERROR_SUCCESS }
}

fn set_ax_bool_true_cf(el: *const c_void, key: &ImmortalCf) -> bool {
    if key.0.is_null() {
        return false;
    }
    // SAFETY: el is a valid AXUIElementRef, key.0 is an immortal CFString, kCFBooleanTrue is a CoreFoundation constant.
    unsafe { AXUIElementSetAttributeValue(el, key.0, kCFBooleanTrue) == K_AX_ERROR_SUCCESS }
}

fn macos_keycode(key: &str) -> Option<u16> {
    match key.trim().to_ascii_lowercase().as_str() {
        "a" => Some(0x00),
        "s" => Some(0x01),
        "d" => Some(0x02),
        "f" => Some(0x03),
        "h" => Some(0x04),
        "g" => Some(0x05),
        "z" => Some(0x06),
        "x" => Some(0x07),
        "c" => Some(0x08),
        "v" => Some(0x09),
        "b" => Some(0x0B),
        "q" => Some(0x0C),
        "w" => Some(0x0D),
        "e" => Some(0x0E),
        "r" => Some(0x0F),
        "y" => Some(0x10),
        "t" => Some(0x11),
        "1" => Some(0x12),
        "2" => Some(0x13),
        "3" => Some(0x14),
        "4" => Some(0x15),
        "6" => Some(0x16),
        "5" => Some(0x17),
        "=" | "equal" => Some(0x18),
        "9" => Some(0x19),
        "7" => Some(0x1A),
        "-" | "minus" => Some(0x1B),
        "8" => Some(0x1C),
        "0" => Some(0x1D),
        "]" => Some(0x1E),
        "o" => Some(0x1F),
        "u" => Some(0x20),
        "[" => Some(0x21),
        "i" => Some(0x22),
        "p" => Some(0x23),
        "return" | "enter" => Some(0x24),
        "l" => Some(0x25),
        "j" => Some(0x26),
        "k" => Some(0x28),
        "n" => Some(0x2D),
        "m" => Some(0x2E),
        "tab" => Some(0x30),
        "space" | " " => Some(0x31),
        "backspace" | "delete" => Some(0x33),
        "escape" | "esc" => Some(0x35),
        "f5" => Some(0x60),
        "f6" => Some(0x61),
        "f7" => Some(0x62),
        "f3" => Some(0x63),
        "f8" => Some(0x64),
        "f9" => Some(0x65),
        "f11" => Some(0x67),
        "f10" => Some(0x6D),
        "f12" => Some(0x6F),
        "home" => Some(0x73),
        "pageup" => Some(0x74),
        "forwarddelete" => Some(0x75),
        "f4" => Some(0x76),
        "end" => Some(0x77),
        "f2" => Some(0x78),
        "pagedown" => Some(0x79),
        "f1" => Some(0x7A),
        "left" | "arrowleft" => Some(0x7B),
        "right" | "arrowright" => Some(0x7C),
        "down" | "arrowdown" => Some(0x7D),
        "up" | "arrowup" => Some(0x7E),
        _ => None,
    }
}

fn modifier_flags(mods: &[String]) -> u64 {
    let mut flags = 0u64;
    for m in mods {
        match m.trim().to_ascii_lowercase().as_str() {
            "cmd" | "command" | "meta" | "super" => flags |= K_CG_EVENT_FLAG_COMMAND,
            "shift" => flags |= K_CG_EVENT_FLAG_SHIFT,
            "alt" | "opt" | "option" => flags |= K_CG_EVENT_FLAG_ALTERNATE,
            "ctrl" | "control" => flags |= K_CG_EVENT_FLAG_CONTROL,
            _ => {}
        }
    }
    flags
}

fn post_unicode_text(
    text: &str,
    pid: Option<u32>,
    mode: ActionMode,
) -> Result<&'static str, DesktopError> {
    let utf16: Vec<u16> = text.encode_utf16().collect();
    for chunk in utf16.chunks(20) {
        // SAFETY: CGEventCreateKeyboardEvent and CGEventKeyboardSetUnicodeString accept valid UTF-16 slice pointers.
        unsafe {
            let down = CfOwned::from_create(CGEventCreateKeyboardEvent(std::ptr::null(), 0, true))
                .ok_or_else(|| {
                    DesktopError::ActionFailed("CGEventCreateKeyboardEvent failed".into())
                })?;
            let up = CfOwned::from_create(CGEventCreateKeyboardEvent(std::ptr::null(), 0, false))
                .ok_or_else(|| {
                DesktopError::ActionFailed("CGEventCreateKeyboardEvent failed".into())
            })?;
            CGEventKeyboardSetUnicodeString(down.as_ptr(), chunk.len(), chunk.as_ptr());
            CGEventKeyboardSetUnicodeString(up.as_ptr(), chunk.len(), chunk.as_ptr());
            if mode != ActionMode::Input {
                if let Some(p) = pid {
                    CGEventPostToPid(p as i32, down.as_ptr());
                    CGEventPostToPid(p as i32, up.as_ptr());
                    continue;
                }
            }
            CGEventPost(K_CG_HID_EVENT_TAP, down.as_ptr());
            CGEventPost(K_CG_HID_EVENT_TAP, up.as_ptr());
        }
    }
    Ok(if mode != ActionMode::Input && pid.is_some() {
        "pid_event"
    } else {
        "synthetic_input"
    })
}

fn post_key(
    key: &str,
    modifiers: &[String],
    pid: Option<u32>,
    mode: ActionMode,
) -> Result<&'static str, DesktopError> {
    let code = macos_keycode(key)
        .ok_or_else(|| DesktopError::InvalidInput(format!("unsupported key {key:?}")))?;
    let flags = modifier_flags(modifiers);
    // SAFETY: CGEventCreateKeyboardEvent returns owned CGEvents released by CfOwned.
    unsafe {
        let down = CfOwned::from_create(CGEventCreateKeyboardEvent(std::ptr::null(), code, true))
            .ok_or_else(|| {
            DesktopError::ActionFailed("CGEventCreateKeyboardEvent failed".into())
        })?;
        let up = CfOwned::from_create(CGEventCreateKeyboardEvent(std::ptr::null(), code, false))
            .ok_or_else(|| {
                DesktopError::ActionFailed("CGEventCreateKeyboardEvent failed".into())
            })?;
        if flags != 0 {
            CGEventSetFlags(down.as_ptr(), flags);
            CGEventSetFlags(up.as_ptr(), flags);
        }
        if mode != ActionMode::Input {
            if let Some(p) = pid {
                CGEventPostToPid(p as i32, down.as_ptr());
                CGEventPostToPid(p as i32, up.as_ptr());
                return Ok("pid_event");
            }
        }
        CGEventPost(K_CG_HID_EVENT_TAP, down.as_ptr());
        CGEventPost(K_CG_HID_EVENT_TAP, up.as_ptr());
    }
    Ok("synthetic_input")
}

fn post_mouse_click(x: f64, y: f64, right: bool, double: bool) -> Result<(), DesktopError> {
    let pt = CGPoint { x, y };
    let (down_ty, up_ty, btn) = if right {
        (
            K_CG_EVENT_RIGHT_MOUSE_DOWN,
            K_CG_EVENT_RIGHT_MOUSE_UP,
            K_CG_MOUSE_BUTTON_RIGHT,
        )
    } else {
        (
            K_CG_EVENT_LEFT_MOUSE_DOWN,
            K_CG_EVENT_LEFT_MOUSE_UP,
            K_CG_MOUSE_BUTTON_LEFT,
        )
    };
    let clicks = if double { 2 } else { 1 };
    // SAFETY: CGEventCreateMouseEvent creates owned events posted to the HID event tap.
    unsafe {
        for c in 1..=clicks {
            let down =
                CfOwned::from_create(CGEventCreateMouseEvent(std::ptr::null(), down_ty, pt, btn))
                    .ok_or_else(|| {
                    DesktopError::ActionFailed("CGEventCreateMouseEvent failed".into())
                })?;
            let up =
                CfOwned::from_create(CGEventCreateMouseEvent(std::ptr::null(), up_ty, pt, btn))
                    .ok_or_else(|| {
                        DesktopError::ActionFailed("CGEventCreateMouseEvent failed".into())
                    })?;
            if clicks > 1 {
                CGEventSetIntegerValueField(down.as_ptr(), K_CG_MOUSE_EVENT_CLICK_STATE, c);
                CGEventSetIntegerValueField(up.as_ptr(), K_CG_MOUSE_EVENT_CLICK_STATE, c);
            }
            CGEventPost(K_CG_HID_EVENT_TAP, down.as_ptr());
            CGEventPost(K_CG_HID_EVENT_TAP, up.as_ptr());
        }
    }
    Ok(())
}

pub fn act(req: &ActRequest, reg: &SnapshotRegistry) -> Result<ActResult, DesktopError> {
    require_ax_permission()?;
    let start = Instant::now();
    let resolved_loc = match req.target_ref.as_deref() {
        Some(r) => Some(reg.resolve(r)?),
        None => None,
    };
    let target_pid = resolved_loc
        .as_ref()
        .map(|l| l.pid)
        .or(req.pid)
        .or_else(|| {
            resolve_target_app(req.app.as_deref(), req.pid, req.window_id)
                .ok()
                .map(|(p, _, _)| p)
        });

    let mut warning = None;
    let delivery: &str = match req.action {
        DesktopAction::Click | DesktopAction::DoubleClick | DesktopAction::RightClick => {
            let mut ax_done = false;
            if req.action == DesktopAction::Click && req.mode != ActionMode::Input {
                if let Some(loc) = &resolved_loc {
                    let (_, el) = relocalize_ax(loc)?;
                    for ax_act in ["AXPress", "AXConfirm", "AXOpen"] {
                        if perform_ax_action(el.as_ptr(), ax_act) {
                            ax_done = true;
                            break;
                        }
                    }
                }
            }
            if ax_done {
                "ax_background"
            } else if req.mode == ActionMode::Background {
                return Err(DesktopError::ActionUnsupported(
                    "element did not accept background AXPress; retry with mode=auto or mode=input"
                        .into(),
                ));
            } else {
                let (cx, cy) = match (req.x, req.y) {
                    (Some(x), Some(y)) => (x, y),
                    _ => resolved_loc
                        .as_ref()
                        .and_then(|l| l.bounds)
                        .map(|b| b.center())
                        .ok_or_else(|| {
                            DesktopError::InvalidInput(
                                "click fallback needs ref with bounds or explicit x/y".into(),
                            )
                        })?,
                };
                post_mouse_click(
                    cx,
                    cy,
                    req.action == DesktopAction::RightClick,
                    req.action == DesktopAction::DoubleClick,
                )?;
                warning = Some("used synthetic mouse fallback on target computer".into());
                "synthetic_input"
            }
        }
        DesktopAction::SetValue => {
            let text = req.text.as_deref().ok_or_else(|| {
                DesktopError::InvalidInput("text is required for set_value".into())
            })?;
            let loc = resolved_loc.as_ref().ok_or_else(|| {
                DesktopError::InvalidInput("ref is required for set_value".into())
            })?;
            let (_, el) = relocalize_ax(loc)?;
            let cf = static_cf();
            if set_ax_string_cf(el.as_ptr(), &cf.ax_value, text) {
                "ax_background"
            } else if req.mode == ActionMode::Background {
                return Err(DesktopError::ActionUnsupported(
                    "element rejected AXSetValue in background".into(),
                ));
            } else {
                let _ = set_ax_bool_true_cf(el.as_ptr(), &cf.ax_focused);
                post_unicode_text(text, Some(loc.pid), req.mode)?
            }
        }
        DesktopAction::Type => {
            let text = req
                .text
                .as_deref()
                .ok_or_else(|| DesktopError::InvalidInput("text is required for type".into()))?;
            if let Some(loc) = &resolved_loc {
                let (_, el) = relocalize_ax(loc)?;
                let cf = static_cf();
                let _ = set_ax_bool_true_cf(el.as_ptr(), &cf.ax_focused);
                if req.mode == ActionMode::Background
                    && set_ax_string_cf(el.as_ptr(), &cf.ax_value, text)
                {
                    "ax_background"
                } else {
                    post_unicode_text(text, Some(loc.pid), req.mode)?
                }
            } else {
                post_unicode_text(text, target_pid, req.mode)?
            }
        }
        DesktopAction::Press => {
            let key = req
                .key
                .as_deref()
                .ok_or_else(|| DesktopError::InvalidInput("key is required for press".into()))?;
            post_key(key, &req.modifiers, target_pid, req.mode)?
        }
        DesktopAction::Scroll => {
            let dy = req.delta_y.unwrap_or(-240.0).clamp(-4000.0, 4000.0) as i32;
            let dx = req.delta_x.unwrap_or(0.0).clamp(-4000.0, 4000.0) as i32;
            // SAFETY: CGEventCreateScrollWheelEvent creates an owned scroll event.
            unsafe {
                let ev = CfOwned::from_create(CGEventCreateScrollWheelEvent(
                    std::ptr::null(),
                    K_CG_SCROLL_EVENT_UNIT_PIXEL,
                    2,
                    dy,
                    dx,
                ))
                .ok_or_else(|| DesktopError::ActionFailed("scroll event creation failed".into()))?;
                if req.mode != ActionMode::Input {
                    if let Some(p) = target_pid {
                        CGEventPostToPid(p as i32, ev.as_ptr());
                    } else {
                        CGEventPost(K_CG_HID_EVENT_TAP, ev.as_ptr());
                    }
                } else {
                    CGEventPost(K_CG_HID_EVENT_TAP, ev.as_ptr());
                }
            }
            if req.mode != ActionMode::Input && target_pid.is_some() {
                "pid_event"
            } else {
                "synthetic_input"
            }
        }
        DesktopAction::Focus | DesktopAction::Raise => {
            let pid = target_pid
                .ok_or_else(|| DesktopError::AppNotFound("target app/pid required".into()))?;
            let app_el = ax_app_element(pid)?;
            let cf = static_cf();
            if let Some(loc) = &resolved_loc {
                if let Ok((_, el)) = relocalize_ax(loc) {
                    let _ = set_ax_bool_true_cf(el.as_ptr(), &cf.ax_focused);
                }
            } else if let Some(first_win) = ax_windows_of(app_el.as_ptr()).first() {
                let _ = perform_ax_action(first_win.as_ptr(), "AXRaise");
            }
            if req.action == DesktopAction::Focus {
                let _ = set_ax_bool_true_cf(app_el.as_ptr(), &cf.ax_frontmost);
            }
            "ax_background"
        }
    };

    Ok(ActResult {
        ok: true,
        delivery: delivery.into(),
        ref_id: req.target_ref.clone(),
        elapsed_ms: start.elapsed().as_millis() as u64,
        warning,
    })
}

pub fn screenshot(
    req: &ScreenshotRequest,
    reg: &SnapshotRegistry,
) -> Result<ScreenshotResult, DesktopError> {
    let start = Instant::now();
    // SAFETY: read-only Screen Recording permission check.
    if !unsafe { CGPreflightScreenCaptureAccess() } {
        return Err(DesktopError::PermissionDenied(
            "macOS Screen Recording permission is required for OmniGet screenshots".into(),
        ));
    }
    let target_win = if req.window_id.is_some() || req.app.is_some() || req.pid.is_some() {
        resolve_target_app(req.app.as_deref(), req.pid, req.window_id)
            .ok()
            .and_then(|(_, _, w)| w)
    } else {
        None
    };

    let capture_jpg = req.format == ImageFormat::Jpeg;
    let raw_ext = if capture_jpg { "jpg" } else { "png" };
    let tmp_raw = std::env::temp_dir().join(format!(
        "omniget-cap-raw-{}.{raw_ext}",
        uuid::Uuid::new_v4().simple()
    ));
    let mut cmd = crate::core::process::std_command("/usr/sbin/screencapture");
    cmd.args(["-x", "-o", "-r", "-t", raw_ext]);
    if let Some(w) = &target_win {
        cmd.args(["-l", &w.id.to_string()]);
    }
    cmd.arg(&tmp_raw);
    let out = cmd
        .output()
        .map_err(|e| DesktopError::CaptureFailed(format!("screencapture: {e}")))?;
    if !out.status.success() || !tmp_raw.is_file() {
        let _ = std::fs::remove_file(&tmp_raw);
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(DesktopError::CaptureFailed(format!(
            "screencapture failed: {}",
            stderr.trim()
        )));
    }
    let raw_bytes = std::fs::read(&tmp_raw)
        .map_err(|e| DesktopError::CaptureFailed(format!("read capture: {e}")))?;
    let _ = std::fs::remove_file(&tmp_raw);

    let img = image::load_from_memory(&raw_bytes)
        .map_err(|e| DesktopError::CaptureFailed(format!("decode capture: {e}")))?;
    let (orig_w, orig_h) = img.dimensions();
    let max_side = req.max_side.clamp(128, 4096);
    let needs_resize = orig_w > max_side || orig_h > max_side;
    let (w, h, ext, encoded) = if !needs_resize && capture_jpg && req.quality >= 80 {
        (orig_w, orig_h, "jpg", raw_bytes)
    } else {
        let resized = if needs_resize {
            img.resize(max_side, max_side, image::imageops::FilterType::Triangle)
        } else {
            img
        };
        let (w, h) = resized.dimensions();
        let (ext, encoded) = super::encode_image(&resized, req.format, req.quality)?;
        (w, h, ext, encoded)
    };

    let hash = format!("{:016x}", xxh3_64(&encoded));
    let key = target_win
        .as_ref()
        .map(|w| format!("win:{}", w.id))
        .unwrap_or_else(|| "screen:main".into());
    let changed = reg.record_frame_hash(&key, &hash);
    let (capture_id, out_path) = super::write_bounded_temp_capture(ext, &encoded)?;
    let base64 = if req.inline_base64 && encoded.len() <= 2 * 1024 * 1024 {
        Some(base64::engine::general_purpose::STANDARD.encode(&encoded))
    } else {
        None
    };

    Ok(ScreenshotResult {
        capture_id,
        hash,
        changed,
        width: w,
        height: h,
        original_width: orig_w,
        original_height: orig_h,
        format: ext.into(),
        bytes: encoded.len(),
        path: Some(out_path.display().to_string()),
        base64,
        window_id: target_win.as_ref().map(|x| x.id),
        app: target_win.as_ref().map(|x| x.app.clone()),
        bounds: target_win
            .as_ref()
            .map(|x| x.bounds)
            .or_else(super::main_screen),
        elapsed_ms: start.elapsed().as_millis() as u64,
        untrusted: true,
    })
}
