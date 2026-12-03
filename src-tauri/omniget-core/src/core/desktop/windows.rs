use std::collections::HashMap;
use std::time::Instant;

use base64::Engine as _;
use image::GenericImageView;
use sysinfo::System;
use xxhash_rust::xxh3::xxh3_64;

use super::refs::{format_ref, ElementLocator, SnapshotRegistry};
use super::types::{
    ActRequest, ActResult, ActionMode, AppInfo, DesktopAction, DesktopError, ElementNode,
    PermissionsStatus, Rect, ScreenshotRequest, ScreenshotResult, SnapshotRequest,
    SnapshotResponse, WindowInfo,
};

pub fn permissions() -> PermissionsStatus {
    PermissionsStatus {
        os: "windows".into(),
        accessibility: true,
        screen_recording: true,
        guide: vec![
            "Windows UI Automation works by default for non-elevated apps; run OmniGet elevated only if you need to control Administrator windows".into(),
        ],
    }
}

pub fn list_windows() -> Result<Vec<WindowInfo>, DesktopError> {
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsWindowVisible,
    };

    struct Collect {
        fg: HWND,
        items: Vec<(u64, u32, String, Rect, bool)>,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: lparam points to Collect live on the stack of list_windows for the duration of EnumWindows.
        let ctx = unsafe { &mut *(lparam as *mut Collect) };
        // SAFETY: Win32 window inspection calls on an HWND passed by EnumWindows.
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return 1;
            }
            let mut buf = vec![0u16; (len as usize) + 1];
            let got = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if got <= 0 {
                return 1;
            }
            let title = String::from_utf16_lossy(&buf[..got as usize]);
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetWindowRect(hwnd, &mut r) == 0 {
                return 1;
            }
            let w = (r.right - r.left) as f64;
            let h = (r.bottom - r.top) as f64;
            if w < 20.0 || h < 20.0 {
                return 1;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 {
                return 1;
            }
            ctx.items.push((
                hwnd as usize as u64,
                pid,
                title,
                Rect {
                    x: r.left as f64,
                    y: r.top as f64,
                    w,
                    h,
                },
                hwnd == ctx.fg,
            ));
        }
        1
    }

    // SAFETY: GetForegroundWindow is read-only.
    let fg = unsafe { GetForegroundWindow() };
    let mut collect = Collect {
        fg,
        items: Vec::new(),
    };
    // SAFETY: callback only accesses collect while EnumWindows executes synchronously on this thread.
    unsafe {
        EnumWindows(Some(callback), (&mut collect as *mut Collect) as LPARAM);
    }

    let mut sys = System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    let windows = collect
        .items
        .into_iter()
        .map(|(id, pid, title, bounds, focused)| {
            let app = sys
                .process(sysinfo::Pid::from_u32(pid))
                .map(|p| p.name().to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("pid:{pid}"));
            WindowInfo {
                id,
                pid,
                app,
                title,
                bounds,
                on_screen: true,
                focused,
            }
        })
        .collect();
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
        if w.focused {
            entry.frontmost = true;
        }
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

fn resolve_window(
    app: Option<&str>,
    pid: Option<u32>,
    window_id: Option<u64>,
) -> Result<WindowInfo, DesktopError> {
    let windows = list_windows()?;
    if let Some(wid) = window_id {
        return windows
            .into_iter()
            .find(|w| w.id == wid)
            .ok_or_else(|| DesktopError::WindowNotFound(format!("window {wid} not found")));
    }
    if let Some(p) = pid {
        return windows
            .into_iter()
            .find(|w| w.pid == p)
            .ok_or_else(|| DesktopError::AppNotFound(format!("no window for pid {p}")));
    }
    if let Some(name) = app.map(str::trim).filter(|s| !s.is_empty()) {
        let needle = name.to_ascii_lowercase();
        if let Some(w) = windows
            .iter()
            .find(|w| {
                w.app.eq_ignore_ascii_case(name)
                    || w.app.to_ascii_lowercase().contains(&needle)
                    || w.title.to_ascii_lowercase().contains(&needle)
            })
            .cloned()
        {
            return Ok(w);
        }
        return Err(DesktopError::AppNotFound(format!(
            "no running window matches {name:?}"
        )));
    }
    windows
        .iter()
        .find(|w| w.focused)
        .cloned()
        .or_else(|| windows.into_iter().next())
        .ok_or_else(|| DesktopError::WindowNotFound("no visible window found".into()))
}

pub fn snapshot(
    req: &SnapshotRequest,
    reg: &SnapshotRegistry,
) -> Result<SnapshotResponse, DesktopError> {
    let start = Instant::now();
    let win = resolve_window(req.app.as_deref(), req.pid, req.window_id)?;
    let max_depth = req.max_depth.clamp(1, 16);
    let max_nodes = req.max_nodes.clamp(1, 400);
    let query = req.query.as_deref().unwrap_or("").replace('\'', "''");

    let script = format!(
        r#"
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new({}))
if ($null -eq $root) {{ '[]'; exit 0 }}
$walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
$q = New-Object System.Collections.Generic.Queue[object]
$q.Enqueue(@($root, 0))
$out = New-Object System.Collections.Generic.List[object]
$scanned = 0
$maxDepth = {}
$maxNodes = {}
$interactiveOnly = ${}
$query = '{}'.ToLowerInvariant()
while ($q.Count -gt 0 -and $scanned -lt 1500 -and $out.Count -lt $maxNodes) {{
  $pair = $q.Dequeue()
  $el = $pair[0]
  $depth = [int]$pair[1]
  $scanned++
  if ($depth -gt 0) {{
    try {{
      $cur = $el.Current
      $role = $cur.ControlType.ProgrammaticName
      $name = $cur.Name
      $isPw = $cur.IsPassword
      $val = $null
      if ($isPw) {{ $val = '[redacted]' }}
      else {{
        $vp = $null
        if ($el.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$vp)) {{
          $val = $vp.Current.Value
        }}
      }}
      $rect = $cur.BoundingRectangle
      $acts = @()
      $p = $null
      if ($el.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$p)) {{ $acts += 'Invoke' }}
      if ($el.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$p)) {{ $acts += 'Toggle' }}
      if ($el.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$p)) {{ $acts += 'Select' }}
      if ($el.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$p)) {{ $acts += 'SetValue' }}
      $keep = (-not $interactiveOnly) -or ($acts.Count -gt 0) -or ($cur.IsKeyboardFocusable)
      if ($keep -and $query.Length -gt 0) {{
        $hay = (($role + ' ' + $name + ' ' + $(if ($isPw) {{ '' }} else {{ $val }})).ToLowerInvariant())
        $keep = $hay.Contains($query)
      }}
      if ($keep) {{
        $b = $null
        if (-not [double]::IsInfinity($rect.Width) -and $rect.Width -gt 0 -and $rect.Height -gt 0) {{
          $b = @{{ x = [math]::Round($rect.X,1); y = [math]::Round($rect.Y,1); w = [math]::Round($rect.Width,1); h = [math]::Round($rect.Height,1) }}
        }}
        $out.Add(@{{
          role = $role; title = $name; value = $val; enabled = [bool]$cur.IsEnabled;
          focused = [bool]$cur.HasKeyboardFocus; actions = $acts; bounds = $b; depth = $depth
        }})
      }}
    }} catch {{}}
  }}
  if ($depth -lt $maxDepth) {{
    try {{
      $child = $walker.GetFirstChild($el)
      $c = 0
      while ($null -ne $child -and $c -lt 80) {{
        $q.Enqueue(@($child, $depth + 1))
        $child = $walker.GetNextSibling($child)
        $c++
      }}
    }} catch {{}}
  }}
}}
$out | ConvertTo-Json -Depth 5 -Compress
"#,
        win.id,
        max_depth,
        max_nodes,
        if req.interactive_only {
            "true"
        } else {
            "false"
        },
        query
    );

    let out = crate::core::process::std_command("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| DesktopError::ActionFailed(format!("uia snapshot: {e}")))?;
    let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let parsed: Vec<serde_json::Value> = if raw.is_empty() || raw == "null" {
        Vec::new()
    } else if raw.starts_with('[') {
        serde_json::from_str(&raw).unwrap_or_default()
    } else {
        serde_json::from_str::<serde_json::Value>(&raw)
            .map(|v| vec![v])
            .unwrap_or_default()
    };

    let mut locators = Vec::with_capacity(parsed.len());
    let mut nodes = Vec::with_capacity(parsed.len());
    for item in parsed {
        let role = item["role"].as_str().unwrap_or("Control").to_string();
        let title = item["title"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let value = item["value"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let actions: Vec<String> = item["actions"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let bounds = serde_json::from_value::<Rect>(item["bounds"].clone()).ok();
        let depth = item["depth"].as_u64().unwrap_or(1) as u8;
        locators.push(ElementLocator {
            pid: win.pid,
            window_index: 0,
            window_id: Some(win.id),
            path: Vec::new(),
            role: role.clone(),
            title: title.clone(),
            bounds,
            actions: actions.clone(),
        });
        nodes.push(ElementNode {
            ref_id: String::new(),
            role,
            title,
            value,
            description: None,
            enabled: item["enabled"].as_bool().unwrap_or(true),
            focused: item["focused"].as_bool().unwrap_or(false),
            actions,
            bounds,
            depth,
        });
    }

    let snapshot_id = reg.insert(locators);
    for (idx, node) in nodes.iter_mut().enumerate() {
        node.ref_id = format_ref(&snapshot_id, idx);
    }

    let scanned = nodes.len();
    Ok(SnapshotResponse {
        snapshot_id,
        app: win.app,
        pid: win.pid,
        window_id: Some(win.id),
        window_title: Some(win.title),
        bounds: Some(win.bounds),
        elements: nodes,
        total_scanned: scanned,
        truncated: scanned >= max_nodes,
        elapsed_ms: start.elapsed().as_millis() as u64,
        untrusted: true,
    })
}

pub fn act(req: &ActRequest, reg: &SnapshotRegistry) -> Result<ActResult, DesktopError> {
    let start = Instant::now();
    let loc = match req.target_ref.as_deref() {
        Some(r) => Some(reg.resolve(r)?),
        None => None,
    };
    let win_id = loc
        .as_ref()
        .and_then(|l| l.window_id)
        .or(req.window_id)
        .or_else(|| {
            resolve_window(req.app.as_deref(), req.pid, req.window_id)
                .ok()
                .map(|w| w.id)
        });

    let delivery = match req.action {
        DesktopAction::Focus | DesktopAction::Raise => {
            let wid =
                win_id.ok_or_else(|| DesktopError::WindowNotFound("window required".into()))?;
            // SAFETY: SetForegroundWindow accepts an HWND.
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(
                    wid as usize as windows_sys::Win32::Foundation::HWND,
                );
            }
            "uia_background"
        }
        DesktopAction::Click | DesktopAction::DoubleClick | DesktopAction::RightClick => {
            if req.mode == ActionMode::Background {
                return Err(DesktopError::ActionUnsupported(
                    "Windows background invoke requires mode=auto or mode=input for this target"
                        .into(),
                ));
            }
            let (cx, cy) = match (req.x, req.y) {
                (Some(x), Some(y)) => (x, y),
                _ => loc
                    .as_ref()
                    .and_then(|l| l.bounds)
                    .map(|b| b.center())
                    .ok_or_else(|| {
                        DesktopError::InvalidInput("click needs ref with bounds or x/y".into())
                    })?,
            };
            let btn = match req.action {
                DesktopAction::RightClick => "right",
                DesktopAction::DoubleClick => "double",
                _ => "left",
            };
            let ps = format!(
                "Add-Type -MemberDefinition '[DllImport(\"user32.dll\")] public static extern bool SetCursorPos(int X, int Y); [DllImport(\"user32.dll\")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);' -Name U -Namespace W; [W.U]::SetCursorPos({}, {}); {}",
                cx.round() as i32,
                cy.round() as i32,
                match btn {
                    "right" => "[W.U]::mouse_event(8,0,0,0,[UIntPtr]::Zero); [W.U]::mouse_event(16,0,0,0,[UIntPtr]::Zero)",
                    "double" => "[W.U]::mouse_event(2,0,0,0,[UIntPtr]::Zero); [W.U]::mouse_event(4,0,0,0,[UIntPtr]::Zero); [W.U]::mouse_event(2,0,0,0,[UIntPtr]::Zero); [W.U]::mouse_event(4,0,0,0,[UIntPtr]::Zero)",
                    _ => "[W.U]::mouse_event(2,0,0,0,[UIntPtr]::Zero); [W.U]::mouse_event(4,0,0,0,[UIntPtr]::Zero)",
                }
            );
            let out = crate::core::process::std_command("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
                .output()
                .map_err(|e| DesktopError::ActionFailed(e.to_string()))?;
            if !out.status.success() {
                return Err(DesktopError::ActionFailed(
                    "windows mouse click failed".into(),
                ));
            }
            "synthetic_input"
        }
        DesktopAction::Type | DesktopAction::SetValue => {
            let text = req
                .text
                .as_deref()
                .ok_or_else(|| DesktopError::InvalidInput("text is required".into()))?;
            let escaped = text.replace('\'', "''");
            let ps = format!(
                "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait('{escaped}')"
            );
            let out = crate::core::process::std_command("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
                .output()
                .map_err(|e| DesktopError::ActionFailed(e.to_string()))?;
            if !out.status.success() {
                return Err(DesktopError::ActionFailed("windows type failed".into()));
            }
            "synthetic_input"
        }
        DesktopAction::Press => {
            let key = req
                .key
                .as_deref()
                .ok_or_else(|| DesktopError::InvalidInput("key is required".into()))?;
            let lowered = key.to_ascii_lowercase();
            let mapped = match lowered.as_str() {
                "return" | "enter" => "{ENTER}",
                "escape" | "esc" => "{ESC}",
                "tab" => "{TAB}",
                "backspace" => "{BACKSPACE}",
                "up" | "arrowup" => "{UP}",
                "down" | "arrowdown" => "{DOWN}",
                "left" | "arrowleft" => "{LEFT}",
                "right" | "arrowright" => "{RIGHT}",
                other => other,
            };
            let ps = format!(
                "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait('{}')",
                mapped.replace('\'', "''")
            );
            let _ = crate::core::process::std_command("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
                .output()
                .map_err(|e| DesktopError::ActionFailed(e.to_string()))?;
            "synthetic_input"
        }
        DesktopAction::Scroll => {
            let dy = req.delta_y.unwrap_or(-240.0).clamp(-4000.0, 4000.0) as i32;
            let ps = format!(
                "Add-Type -MemberDefinition '[DllImport(\"user32.dll\")] public static extern void mouse_event(uint f, uint dx, uint dy, int d, UIntPtr e);' -Name U -Namespace W; [W.U]::mouse_event(2048,0,0,{dy},[UIntPtr]::Zero)"
            );
            let _ = crate::core::process::std_command("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
                .output()
                .map_err(|e| DesktopError::ActionFailed(e.to_string()))?;
            "synthetic_input"
        }
    };

    Ok(ActResult {
        ok: true,
        delivery: delivery.into(),
        ref_id: req.target_ref.clone(),
        elapsed_ms: start.elapsed().as_millis() as u64,
        warning: None,
    })
}

pub fn screenshot(
    req: &ScreenshotRequest,
    reg: &SnapshotRegistry,
) -> Result<ScreenshotResult, DesktopError> {
    let start = Instant::now();
    let win = if req.window_id.is_some() || req.app.is_some() || req.pid.is_some() {
        resolve_window(req.app.as_deref(), req.pid, req.window_id).ok()
    } else {
        None
    };
    let tmp_png = std::env::temp_dir().join(format!(
        "omniget-cap-raw-{}.png",
        uuid::Uuid::new_v4().simple()
    ));
    let out_str = tmp_png.display().to_string().replace('\'', "''");
    let ps = if let Some(w) = &win {
        format!(
            "Add-Type -AssemblyName System.Drawing; $bmp = New-Object System.Drawing.Bitmap({}, {}); $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen({}, {}, 0, 0, $bmp.Size); $bmp.Save('{out_str}', [System.Drawing.Imaging.ImageFormat]::Png); $g.Dispose(); $bmp.Dispose()",
            (w.bounds.w.max(1.0)) as i32,
            (w.bounds.h.max(1.0)) as i32,
            w.bounds.x as i32,
            w.bounds.y as i32
        )
    } else {
        format!(
            "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $bmp = New-Object System.Drawing.Bitmap($b.Width, $b.Height); $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size); $bmp.Save('{out_str}', [System.Drawing.Imaging.ImageFormat]::Png); $g.Dispose(); $bmp.Dispose()"
        )
    };
    let out = crate::core::process::std_command("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
        .output()
        .map_err(|e| DesktopError::CaptureFailed(e.to_string()))?;
    if !out.status.success() || !tmp_png.is_file() {
        let _ = std::fs::remove_file(&tmp_png);
        return Err(DesktopError::CaptureFailed(
            "windows screenshot failed".into(),
        ));
    }
    let raw_bytes =
        std::fs::read(&tmp_png).map_err(|e| DesktopError::CaptureFailed(e.to_string()))?;
    let _ = std::fs::remove_file(&tmp_png);

    let img = image::load_from_memory(&raw_bytes)
        .map_err(|e| DesktopError::CaptureFailed(e.to_string()))?;
    let (orig_w, orig_h) = img.dimensions();
    let max_side = req.max_side.clamp(128, 4096);
    let resized = if orig_w > max_side || orig_h > max_side {
        img.resize(max_side, max_side, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let (w, h) = resized.dimensions();
    let (ext, encoded) = super::encode_image(&resized, req.format, req.quality)?;
    let hash = format!("{:016x}", xxh3_64(&encoded));
    let key = win
        .as_ref()
        .map(|x| format!("win:{}", x.id))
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
        window_id: win.as_ref().map(|x| x.id),
        app: win.as_ref().map(|x| x.app.clone()),
        bounds: win.as_ref().map(|x| x.bounds),
        elapsed_ms: start.elapsed().as_millis() as u64,
        untrusted: true,
    })
}
