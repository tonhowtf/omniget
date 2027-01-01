use std::sync::atomic::{AtomicU32, Ordering};

use omniget_core::core::desktop::screen::Display;
use omniget_link::proto::Permissions;
use omniget_link::{net, says, LinkError, Result};
use serde_json::json;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, PhysicalPosition, PhysicalSize,
    UserAttentionType, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

use super::desk::EVENT;
use super::seats::{self, Seat, To};
use crate::commands::pet::{corner_position, Corner, WorkArea};

pub const GUESTS: &str = "computer-guests";
pub const INK: &str = "computer-ink";
const VIEW: &str = "computer-view-";
const FILES: &str = "computer-files-";

const GUESTS_W: f64 = 360.0;
const GUESTS_H: f64 = 520.0;
const MARGIN: f64 = 16.0;

fn page<'a>(
    app: &'a AppHandle,
    label: &str,
    route: &str,
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(route.into()));
    #[cfg(any(windows, target_os = "linux"))]
    let builder = match crate::core::portable::portable_webview_dir_from_env() {
        Some(dir) => builder.data_directory(dir),
        None => builder,
    };
    crate::core::portable::with_profile_webview_dir(builder)
}

fn number() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn front(window: &WebviewWindow) {
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

pub fn open(app: &AppHandle, to: To, want: Permissions) -> Result<()> {
    let service = super::service(app)?;
    let known = |pin: &str| {
        let found = service.computers().into_iter().find(|c| c.pin == pin);
        found.map(|c| c.name)
    };
    let offered = |pin: &str| {
        let found = service.offered().into_iter().find(|g| g.pin == pin);
        found.map(|g| g.name)
    };
    let (to, name) = match to {
        To::Address(address) => {
            net::parse_address(&address)?;
            (To::Address(address.clone()), Some(address))
        }
        To::Known(pin) => (To::Known(pin.clone()), known(&pin)),
        To::Offer(pin) => match offered(&pin) {
            Some(name) => (To::Offer(pin), Some(name)),
            None => (To::Known(pin.clone()), known(&pin)),
        },
    };
    let name = name.ok_or_else(|| LinkError::NotFound(says::NOT_FOUND.into()))?;
    open_session(app, Seat::new(to, name, want));
    Ok(())
}

pub fn open_session(app: &AppHandle, seat: Seat) {
    if let Some(label) = seats::window_for(&seat) {
        let again = seats::again(&label, seat);
        if let Some(window) = app.get_webview_window(&label) {
            if again {
                let _ = app.emit(EVENT, json!({ "event": "again", "window": label }));
            }
            front(&window);
        }
        return;
    }
    let label = format!("{VIEW}{}", number());
    let title = seat.name.clone();
    seats::sit(&label, seat);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let built = page(&app, &label, "/computer")
            .title(title)
            .inner_size(1280.0, 820.0)
            .min_inner_size(560.0, 420.0)
            .resizable(true)
            .focused(true)
            .build();
        match built {
            Ok(window) => {
                let (app, label) = (app.clone(), label.clone());
                window.on_window_event(move |event| {
                    if matches!(event, WindowEvent::Destroyed) {
                        seats::leave(&app, &label);
                    }
                });
            }
            Err(e) => {
                tracing::warn!("[link] session window: {e}");
                seats::leave(&app, &label);
            }
        }
    });
}

pub fn open_files(app: &AppHandle, pin: &str, name: &str) {
    let label = format!("{FILES}{}", number());
    let route = format!("/computer-files?pin={}", urlencoding::encode(pin));
    let (app, title) = (app.clone(), name.to_string());
    tauri::async_runtime::spawn(async move {
        let built = page(&app, &label, &route)
            .title(title)
            .inner_size(1040.0, 680.0)
            .min_inner_size(640.0, 420.0)
            .resizable(true)
            .focused(true)
            .build();
        if let Err(e) = built {
            tracing::warn!("[link] files window: {e}");
        }
    });
}

pub fn show_guests(app: &AppHandle, urgent: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        static OPENING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _one = OPENING.lock().await;
        let window = match app.get_webview_window(GUESTS) {
            Some(window) => window,
            None => match guests(&app) {
                Ok(window) => window,
                Err(e) => {
                    tracing::warn!("[link] permission window: {e}");
                    return;
                }
            },
        };
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_always_on_top(true);
        if urgent {
            let _ = window.request_user_attention(Some(UserAttentionType::Critical));
        }
    });
}

fn guests(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let window = page(app, GUESTS, "/computer-guests")
        .title("OmniGet")
        .inner_size(GUESTS_W, GUESTS_H)
        .resizable(false)
        .maximizable(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .accept_first_mouse(false)
        .focused(false)
        .build()?;
    let app = app.clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::CloseRequested { .. }) {
            super::guests::turn_away(&app);
        }
    });
    park(&window, GUESTS_H);
    Ok(window)
}

fn park(window: &WebviewWindow, height: f64) {
    let Ok(Some(monitor)) = window.primary_monitor() else {
        return;
    };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let (at, size): (LogicalPosition<f64>, LogicalSize<f64>) =
        (area.position.to_logical(scale), area.size.to_logical(scale));
    let (x, y) = corner_position(
        Corner::BottomRight,
        WorkArea {
            x: at.x,
            y: at.y,
            w: size.width,
            h: size.height,
        },
        GUESTS_W,
        height,
        MARGIN,
    );
    let _ = window.set_position(LogicalPosition::new(x, y));
}

pub fn fit_guests(app: &AppHandle, height: f64) {
    let Some(window) = app.get_webview_window(GUESTS) else {
        return;
    };
    let height = height.clamp(120.0, 760.0);
    let scale = window.scale_factor().unwrap_or(1.0);
    let old = window
        .inner_size()
        .map_or(GUESTS_H, |s| s.to_logical::<f64>(scale).height);
    if (old - height).abs() < 1.0 {
        return;
    }
    let at = window.outer_position().ok();
    let _ = window.set_size(LogicalSize::new(GUESTS_W, height));
    if let Some(at) = at {
        let at = at.to_logical::<f64>(scale);
        let _ = window.set_position(LogicalPosition::new(at.x, (at.y + old - height).max(0.0)));
    }
}

pub fn show_ink(app: &AppHandle, display: Display) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        static OPENING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _one = OPENING.lock().await;
        let window = match app.get_webview_window(INK) {
            Some(window) => window,
            None => {
                let built = page(&app, INK, "/computer-ink")
                    .title("OmniGet")
                    .transparent(true)
                    .decorations(false)
                    .shadow(false)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .visible_on_all_workspaces(true)
                    .focused(false)
                    .focusable(false)
                    .resizable(false)
                    .visible(false)
                    .build();
                match built {
                    Ok(window) => window,
                    Err(e) => {
                        tracing::warn!("[link] drawing window: {e}");
                        return;
                    }
                }
            }
        };
        let _ = window.set_ignore_cursor_events(true);
        let b = display.bounds;
        if cfg!(target_os = "macos") {
            let _ = window.set_size(LogicalSize::new(b.w, b.h));
            let _ = window.set_position(LogicalPosition::new(b.x, b.y));
        } else {
            // WHY: moving between monitors with different scales makes Windows resize the window.
            let _ = window.set_position(PhysicalPosition::new(b.x, b.y));
            let _ = window.set_size(PhysicalSize::new(b.w, b.h));
        }
        let _ = window.show();
    });
}

pub fn close(app: &AppHandle, label: &str) {
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.destroy();
    }
}
