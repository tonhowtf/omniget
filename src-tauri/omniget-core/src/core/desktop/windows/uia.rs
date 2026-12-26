use std::collections::VecDeque;
use std::time::{Duration, Instant};

use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, CUIAutomation8, ExpandCollapseState_Expanded, IUIAutomation, IUIAutomation2,
    IUIAutomationCacheRequest, IUIAutomationCondition, IUIAutomationElement,
    IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern,
    IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern, IUIAutomationValuePattern,
    TreeScope_Children, UIA_BoundingRectanglePropertyId, UIA_ControlTypePropertyId,
    UIA_ExpandCollapsePatternId, UIA_HasKeyboardFocusPropertyId, UIA_InvokePatternId,
    UIA_IsEnabledPropertyId, UIA_IsExpandCollapsePatternAvailablePropertyId,
    UIA_IsInvokePatternAvailablePropertyId, UIA_IsKeyboardFocusablePropertyId,
    UIA_IsPasswordPropertyId, UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_IsTogglePatternAvailablePropertyId, UIA_IsValuePatternAvailablePropertyId,
    UIA_NamePropertyId, UIA_SelectionItemPatternId, UIA_TogglePatternId, UIA_ValuePatternId,
    UIA_ValueValuePropertyId, UIA_E_TIMEOUT, UIA_PROPERTY_ID,
};

use crate::core::desktop::refs::ElementLocator;
use crate::core::desktop::types::{DesktopError, Rect};

const MAX_SCANNED: usize = 3000;
const MAX_CHILDREN: i32 = 200;
const MAX_TEXT: usize = 2000;
const SCAN_BUDGET: Duration = Duration::from_secs(12);
const PROVIDER_TIMEOUT_MS: u32 = 4000;

const CONTROL_TYPES: [&str; 41] = [
    "Button",
    "Calendar",
    "CheckBox",
    "ComboBox",
    "Edit",
    "Hyperlink",
    "Image",
    "ListItem",
    "List",
    "Menu",
    "MenuBar",
    "MenuItem",
    "ProgressBar",
    "RadioButton",
    "ScrollBar",
    "Slider",
    "Spinner",
    "StatusBar",
    "Tab",
    "TabItem",
    "Text",
    "ToolBar",
    "ToolTip",
    "Tree",
    "TreeItem",
    "Custom",
    "Group",
    "Thumb",
    "DataGrid",
    "DataItem",
    "Document",
    "SplitButton",
    "Window",
    "Pane",
    "Header",
    "HeaderItem",
    "Table",
    "TitleBar",
    "Separator",
    "SemanticZoom",
    "AppBar",
];

pub fn role_name(control_type: i32) -> &'static str {
    usize::try_from(control_type - 50_000)
        .ok()
        .and_then(|at| CONTROL_TYPES.get(at))
        .copied()
        .unwrap_or("Control")
}

pub struct Found {
    pub role: &'static str,
    pub title: Option<String>,
    pub value: Option<String>,
    pub enabled: bool,
    pub focused: bool,
    pub actions: Vec<String>,
    pub bounds: Option<Rect>,
    pub depth: u8,
    pub path: Vec<usize>,
}

pub struct Scan {
    pub found: Vec<Found>,
    pub scanned: usize,
    pub truncated: bool,
}

pub struct Limits<'a> {
    pub max_depth: u8,
    pub max_nodes: usize,
    pub interactive_only: bool,
    pub query: &'a str,
}

pub enum Invoked {
    Done,
    Unconfirmed,
    Unsupported,
}

struct ComScope(bool);

impl ComScope {
    fn enter() -> Self {
        // SAFETY: a successful call is balanced by CoUninitialize on the same thread in Drop.
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for ComScope {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: pairs with the successful CoInitializeEx of this thread, after every COM pointer is gone.
            unsafe { CoUninitialize() }
        }
    }
}

pub struct Session {
    automation: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    everything: IUIAutomationCondition,
    _com: ComScope,
}

fn failed(what: &str) -> impl Fn(windows::core::Error) -> DesktopError + '_ {
    move |e| DesktopError::ActionFailed(format!("{what}: {}", e.message()))
}

fn is_timeout(error: &windows::core::Error) -> bool {
    error.code().0 as u32 == UIA_E_TIMEOUT
}

fn clean(text: BSTR) -> Option<String> {
    let text = text.to_string();
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.chars().take(MAX_TEXT).collect())
}

fn cached_flag(element: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> bool {
    // SAFETY: reads a property already fetched into this process by the cache request.
    unsafe { element.GetCachedPropertyValue(property) }
        .ok()
        .and_then(|v| bool::try_from(&v).ok())
        .unwrap_or(false)
}

impl Session {
    pub fn open() -> Result<Self, DesktopError> {
        let com = ComScope::enter();
        // SAFETY: COM is initialized on this thread and every returned pointer is owned by a smart pointer.
        unsafe {
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                    .or_else(|_| CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER))
                    .map_err(failed("start UI Automation"))?;
            if let Ok(limits) = automation.cast::<IUIAutomation2>() {
                let _ = limits.SetConnectionTimeout(PROVIDER_TIMEOUT_MS);
                let _ = limits.SetTransactionTimeout(PROVIDER_TIMEOUT_MS);
            }
            let cache = automation
                .CreateCacheRequest()
                .map_err(failed("prepare UI Automation"))?;
            for property in [
                UIA_ControlTypePropertyId,
                UIA_NamePropertyId,
                UIA_IsPasswordPropertyId,
                UIA_IsEnabledPropertyId,
                UIA_HasKeyboardFocusPropertyId,
                UIA_IsKeyboardFocusablePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_IsInvokePatternAvailablePropertyId,
                UIA_IsTogglePatternAvailablePropertyId,
                UIA_IsSelectionItemPatternAvailablePropertyId,
                UIA_IsExpandCollapsePatternAvailablePropertyId,
                UIA_IsValuePatternAvailablePropertyId,
                UIA_ValueValuePropertyId,
            ] {
                cache
                    .AddProperty(property)
                    .map_err(failed("prepare UI Automation"))?;
            }
            let everything = automation
                .ControlViewCondition()
                .map_err(failed("prepare UI Automation"))?;
            Ok(Self {
                automation,
                cache,
                everything,
                _com: com,
            })
        }
    }

    fn root(&self, window: u64) -> Result<IUIAutomationElement, DesktopError> {
        // SAFETY: an invalid window handle is reported as an error by UI Automation.
        unsafe {
            self.automation
                .ElementFromHandleBuildCache(HWND(window as usize as *mut _), &self.cache)
        }
        .map_err(|e| DesktopError::WindowNotFound(format!("window {window}: {}", e.message())))
    }

    fn children(&self, parent: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
        // SAFETY: the array and its elements are owned COM pointers read within their bounds.
        unsafe {
            let Ok(found) =
                parent.FindAllBuildCache(TreeScope_Children, &self.everything, &self.cache)
            else {
                return Vec::new();
            };
            let count = found.Length().unwrap_or(0).clamp(0, MAX_CHILDREN);
            (0..count)
                .filter_map(|i| found.GetElement(i).ok())
                .collect()
        }
    }

    pub fn scan(&self, window: u64, limits: &Limits<'_>) -> Result<Scan, DesktopError> {
        let started = Instant::now();
        let query = limits.query.trim().to_lowercase();
        let mut queue = VecDeque::from([(self.root(window)?, 0u8, Vec::new())]);
        let mut scan = Scan {
            found: Vec::new(),
            scanned: 0,
            truncated: false,
        };
        while let Some((element, depth, path)) = queue.pop_front() {
            if scan.scanned >= MAX_SCANNED
                || scan.found.len() >= limits.max_nodes
                || started.elapsed() > SCAN_BUDGET
            {
                scan.truncated = true;
                break;
            }
            scan.scanned += 1;
            if depth > 0 {
                let node = describe(&element, depth, &path);
                if keep(&node, limits.interactive_only, &query, focusable(&element)) {
                    scan.found.push(node);
                }
            }
            if depth < limits.max_depth {
                for (at, child) in self.children(&element).into_iter().enumerate() {
                    let mut child_path = path.clone();
                    child_path.push(at);
                    queue.push_back((child, depth + 1, child_path));
                }
            }
        }
        Ok(scan)
    }

    pub fn find(&self, locator: &ElementLocator) -> Result<IUIAutomationElement, DesktopError> {
        let stale = || {
            DesktopError::StaleRef(format!(
                "the {} {:?} is no longer where the snapshot saw it",
                locator.role,
                locator.title.as_deref().unwrap_or("")
            ))
        };
        let mut element = self.root(locator.window_id.ok_or_else(stale)?)?;
        let Some((last, parents)) = locator.path.split_last() else {
            return Err(stale());
        };
        for at in parents {
            element = self
                .children(&element)
                .into_iter()
                .nth(*at)
                .ok_or_else(stale)?;
        }
        let mut siblings = self.children(&element);
        let same = |e: &IUIAutomationElement| {
            let node = describe(e, 0, &[]);
            node.role == locator.role && node.title == locator.title
        };
        if siblings.get(*last).is_some_and(&same) {
            return Ok(siblings.swap_remove(*last));
        }
        siblings.into_iter().find(same).ok_or_else(stale)
    }
}

fn focusable(element: &IUIAutomationElement) -> bool {
    // SAFETY: reads a property already fetched into this process by the cache request.
    unsafe { element.CachedIsKeyboardFocusable() }.is_ok_and(|v| v.as_bool())
}

pub fn bounds(element: &IUIAutomationElement) -> Option<Rect> {
    // SAFETY: reads a property already fetched into this process by the cache request.
    let r = unsafe { element.CachedBoundingRectangle() }.ok()?;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    (w > 0 && h > 0).then(|| Rect {
        x: f64::from(r.left),
        y: f64::from(r.top),
        w: f64::from(w),
        h: f64::from(h),
    })
}

fn describe(element: &IUIAutomationElement, depth: u8, path: &[usize]) -> Found {
    let actions = [
        (UIA_IsInvokePatternAvailablePropertyId, "Invoke"),
        (UIA_IsTogglePatternAvailablePropertyId, "Toggle"),
        (UIA_IsSelectionItemPatternAvailablePropertyId, "Select"),
        (UIA_IsExpandCollapsePatternAvailablePropertyId, "Expand"),
        (UIA_IsValuePatternAvailablePropertyId, "SetValue"),
    ]
    .into_iter()
    .filter(|(property, _)| cached_flag(element, *property))
    .map(|(_, name)| name.to_string())
    .collect();
    // SAFETY: every getter reads a property already fetched into this process by the cache request.
    let (role, title, secret, enabled, focused) = unsafe {
        (
            element.CachedControlType().map_or(0, |c| c.0),
            element.CachedName().ok().and_then(clean),
            element.CachedIsPassword().is_ok_and(|v| v.as_bool()),
            element.CachedIsEnabled().is_ok_and(|v| v.as_bool()),
            element.CachedHasKeyboardFocus().is_ok_and(|v| v.as_bool()),
        )
    };
    let value = if secret {
        Some("[redacted]".to_string())
    } else {
        // SAFETY: reads a property already fetched into this process by the cache request.
        unsafe { element.GetCachedPropertyValue(UIA_ValueValuePropertyId) }
            .ok()
            .and_then(|v| BSTR::try_from(&v).ok())
            .and_then(clean)
    };
    Found {
        role: role_name(role),
        title,
        value,
        enabled,
        focused,
        actions,
        bounds: bounds(element),
        depth,
        path: path.to_vec(),
    }
}

fn keep(node: &Found, interactive_only: bool, query: &str, focusable: bool) -> bool {
    if interactive_only && node.actions.is_empty() && !focusable {
        return false;
    }
    if query.is_empty() {
        return true;
    }
    let value = node.value.as_deref().filter(|v| *v != "[redacted]");
    [Some(node.role), node.title.as_deref(), value]
        .into_iter()
        .flatten()
        .any(|text| text.to_lowercase().contains(query))
}

fn outcome(result: windows::core::Result<()>) -> Option<Invoked> {
    match result {
        Ok(()) => Some(Invoked::Done),
        Err(e) if is_timeout(&e) => Some(Invoked::Unconfirmed),
        Err(_) => None,
    }
}

pub fn invoke(element: &IUIAutomationElement) -> Invoked {
    // SAFETY: each pattern is requested by its own id and used through its typed interface.
    unsafe {
        if let Ok(p) =
            element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
        {
            if let Some(done) = outcome(p.Invoke()) {
                return done;
            }
        }
        if let Ok(p) =
            element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
        {
            if let Some(done) = outcome(p.Toggle()) {
                return done;
            }
        }
        if let Ok(p) = element
            .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
        {
            if let Some(done) = outcome(p.Select()) {
                return done;
            }
        }
        if let Ok(p) = element
            .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
        {
            let open = p
                .CurrentExpandCollapseState()
                .is_ok_and(|s| s == ExpandCollapseState_Expanded);
            let result = if open { p.Collapse() } else { p.Expand() };
            if let Some(done) = outcome(result) {
                return done;
            }
        }
    }
    Invoked::Unsupported
}

pub fn set_value(element: &IUIAutomationElement, text: &str) -> bool {
    // SAFETY: the pattern is requested by its own id and used through its typed interface.
    unsafe {
        element
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .is_ok_and(|p| {
                !p.CurrentIsReadOnly().is_ok_and(|v| v.as_bool())
                    && p.SetValue(&BSTR::from(text)).is_ok()
            })
    }
}

pub fn focus(element: &IUIAutomationElement) -> bool {
    // SAFETY: asks the provider to focus an element this session still holds.
    unsafe { element.SetFocus() }.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(role: &'static str, title: &str, value: Option<&str>, actions: &[&str]) -> Found {
        Found {
            role,
            title: Some(title.into()),
            value: value.map(str::to_string),
            enabled: true,
            focused: false,
            actions: actions.iter().map(|a| a.to_string()).collect(),
            bounds: None,
            depth: 1,
            path: vec![0],
        }
    }

    #[test]
    fn control_types_have_readable_names() {
        assert_eq!(role_name(50_000), "Button");
        assert_eq!(role_name(50_004), "Edit");
        assert_eq!(role_name(50_032), "Window");
        assert_eq!(role_name(50_040), "AppBar");
        assert_eq!(role_name(0), "Control");
        assert_eq!(role_name(99_999), "Control");
    }

    #[test]
    fn plain_text_is_left_out_when_only_controls_are_wanted() {
        let label = node("Text", "Hello", None, &[]);
        assert!(!keep(&label, true, "", false));
        assert!(keep(&label, false, "", false));
        assert!(keep(&label, true, "", true));
        assert!(keep(
            &node("Button", "Save", None, &["Invoke"]),
            true,
            "sav",
            false
        ));
    }

    #[test]
    fn a_search_never_matches_a_hidden_password() {
        let secret = node("Edit", "Password", Some("[redacted]"), &["SetValue"]);
        assert!(!keep(&secret, true, "redacted", true));
        assert!(keep(&secret, true, "password", true));
    }
}
