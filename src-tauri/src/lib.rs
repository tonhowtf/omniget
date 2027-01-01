#![recursion_limit = "256"]

#[cfg(feature = "dev-dylib")]
#[allow(unused_imports)]
use omniget_dev_dylib as _;

use std::collections::HashMap;
use std::sync::Arc;
use tauri::Manager;
use tauri_plugin_deep_link::DeepLinkExt;

use tokio_util::sync::CancellationToken;

pub struct P2pSendHandle {
    pub cancel_token: CancellationToken,
    pub paused: Arc<std::sync::atomic::AtomicBool>,
}
pub type ActiveP2pSends = Arc<tokio::sync::Mutex<HashMap<String, P2pSendHandle>>>;

pub mod agentkit_boot;
pub mod approvals;
pub mod bridge_tokens;
pub mod canvas;
pub mod commands;
pub mod company;
pub mod connect;
pub mod cookies;
pub mod core;
pub mod device;
pub mod extension_storage;
pub mod external_url;
mod handlers;
pub mod hotkey;
pub mod ipc_guard;
pub mod jobs;
pub(crate) mod omniget_ipc;
#[cfg(test)]
mod perf_bench;
pub use jobs::{commands as job_commands, workflow as job_workflow};
pub mod limits_strip;
pub mod link;
pub mod llm;
pub use llm::{
    attention as llm_attention, audit as llm_audit, budget as llm_budget, manager as llm_manager,
};
pub mod local_bridge;
pub use local_bridge::{
    agentkit as local_bridge_agentkit, canvas as local_bridge_canvas,
    company as local_bridge_company, debug as local_bridge_debug, jobs as local_bridge_jobs,
    observe as local_bridge_observe, remote as local_bridge_remote,
    telegram as local_bridge_telegram, tools as local_bridge_tools, wmb as local_bridge_wmb,
};
pub mod mcp;
pub mod missions;
pub mod models;
mod native_agent;
use native_agent::{
    export as native_agent_export, media as native_agent_media, record as native_agent_record,
};
mod native_capture;
pub mod platforms;
pub mod portal;
pub mod preview;
pub mod profile;
pub mod pty;
pub mod quick_panel;
pub mod secrets;
mod startup_log;
pub mod storage;
pub mod threads_host;
pub mod tray;
pub mod usage_tray;

pub fn ensure_tool_providers() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        omniget_core::core::llm::tool_table::register_provider(omniget_washmybelly::tools::entries);
        omniget_core::core::llm::tool_table::register_provider(omniget_telegram::tools::entries);
    });
}

struct DesktopAppHooks;

impl omniget_app_hooks::AppHooks for DesktopAppHooks {
    fn mcp_ask_first(&self) -> bool {
        crate::mcp::access::get().ask_first
    }

    fn browser_show(
        &self,
        url: Option<String>,
        force: Option<bool>,
    ) -> omniget_app_hooks::BoxFuture<Result<serde_json::Value, String>> {
        Box::pin(crate::commands::global_dl::gd_browser_show(url, force))
    }

    fn reveal_file(&self, path: String) -> omniget_app_hooks::BoxFuture<Result<(), String>> {
        Box::pin(crate::commands::downloads::reveal_file(path))
    }

    fn load_settings(&self) -> omniget_core::models::settings::AppSettings {
        crate::storage::settings_repository::global().settings()
    }
}

struct DesktopCookieProvider;

impl omniget_core::platforms::cookie_provider::CookieProvider for DesktopCookieProvider {
    fn cookie_path_for(&self, domain: &str) -> Option<std::path::PathBuf> {
        let root = crate::cookies::root_domain_of(domain);
        if root.is_empty() {
            return None;
        }

        let slug = omniget_core::core::log_hook::current_cookie_slug();
        let path = crate::cookies::account_path_for_consumer(&root, slug.as_deref())
            .or_else(|| crate::cookies::account_path_for_consumer(&root, None))?;
        crate::cookies::touch_last_used(&root, slug.as_deref().unwrap_or("_default"));
        Some(path)
    }

    fn cookie_path_for_account(&self, domain: &str, slug: &str) -> Option<std::path::PathBuf> {
        let root = crate::cookies::root_domain_of(domain);
        if root.is_empty() {
            return None;
        }
        let path = crate::cookies::account_path_for_consumer(&root, Some(slug))?;
        crate::cookies::touch_last_used(&root, slug);
        Some(path)
    }

    fn manual_cookie_header(&self, domain: &str) -> Option<String> {
        let root = crate::cookies::root_domain_of(domain);
        if root != "x.com" && root != "twitter.com" {
            return None;
        }

        let raw = storage::settings_repository::global()
            .settings()
            .advanced
            .twitter_manual_cookie;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }

        let parsed = core::cookie_parser::parse_cookie_input(trimmed, "");
        if !parsed.cookie_string.trim().is_empty() {
            Some(parsed.cookie_string)
        } else {
            Some(trimmed.to_string())
        }
    }
}

struct DesktopBilibiliRuntimeProvider;

impl omniget_core::platforms::bilibili::BilibiliRuntimeProvider for DesktopBilibiliRuntimeProvider {
    fn active_account_slug(&self) -> Option<String> {
        let registry = crate::cookies::load_registry();
        let bucket = registry.buckets.get("bilibili.com")?;

        if let Some(selected) = omniget_core::core::log_hook::current_cookie_slug() {
            if bucket
                .accounts
                .iter()
                .any(|a| a.slug == selected && a.slug != "_anonymous" && a.cookie_count > 0)
            {
                return Some(selected);
            }
        }

        let native = bucket
            .accounts
            .iter()
            .filter(|a| a.slug != "_anonymous" && a.slug != "_default" && a.cookie_count > 0)
            .max_by_key(|a| a.last_used_at_ms.unwrap_or(a.captured_at_ms))
            .map(|a| a.slug.clone());
        if native.is_some() {
            return native;
        }

        bucket
            .accounts
            .iter()
            .filter(|a| a.slug == "_default" && a.cookie_count > 0)
            .find(|a| desktop_bilibili_slug_has_session_cookie(&a.slug))
            .map(|a| a.slug.clone())
    }

    fn settings(&self) -> omniget_core::models::settings::AppSettings {
        storage::settings_repository::global().settings()
    }

    fn persist_account(
        &self,
        cookies: &[omniget_core::platforms::bilibili::BilibiliAuthCookie],
        uname: &str,
        source_label: &str,
    ) -> Result<String, String> {
        let slug = omniget_core::platforms::bilibili::auth::slug_from_uname(uname);
        let entries: Vec<crate::extension_storage::ExtensionCookie> = cookies
            .iter()
            .map(|cookie| crate::extension_storage::ExtensionCookie {
                domain: cookie.domain.clone(),
                http_only: cookie.http_only,
                path: cookie.path.clone(),
                secure: cookie.secure,
                expires: cookie.expires,
                name: cookie.name.clone(),
                value: cookie.value.clone(),
                host_only: cookie.host_only,
                same_site: cookie.same_site.clone(),
            })
            .collect();

        crate::cookies::storage::write_account_file("bilibili.com", &slug, &entries)
            .map_err(|e| e.to_string())?;

        let _registry_guard = crate::cookies::storage::lock_registry();
        let mut registry = crate::cookies::storage::load_registry();
        let now_ms = crate::cookies::storage::current_unix_ms();
        let bucket = registry
            .buckets
            .entry("bilibili.com".to_string())
            .or_insert_with(|| crate::cookies::storage::BucketEntry {
                platform_kind: "bilibili".to_string(),
                accounts: Vec::new(),
                default_slug: None,
            });
        bucket.platform_kind = "bilibili".to_string();

        let alias = format!("{} · {}", uname, source_label);
        if let Some(existing) = bucket.accounts.iter_mut().find(|a| a.slug == slug) {
            existing.captured_at_ms = now_ms;
            existing.cookie_count = entries.len();
            existing.source_label = Some(source_label.to_string());
            existing.alias = alias;
        } else {
            bucket.accounts.push(crate::cookies::storage::AccountEntry {
                slug: slug.clone(),
                alias,
                source_url: Some("https://www.bilibili.com".to_string()),
                source_label: Some(source_label.to_string()),
                captured_at_ms: now_ms,
                cookie_count: entries.len(),
                last_used_at_ms: Some(now_ms),
            });
        }

        crate::cookies::storage::save_registry(&registry).map_err(|e| e.to_string())?;
        Ok(slug)
    }
}

fn desktop_bilibili_slug_has_session_cookie(slug: &str) -> bool {
    let path = match crate::cookies::account_path_for_consumer("bilibili.com", Some(slug)) {
        Some(p) => p,
        None => return false,
    };
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return false,
    };
    content.lines().any(|line| {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            return false;
        }
        line.split('\t').nth(5) == Some("SESSDATA")
    })
}

pub struct AppState {
    pub active_downloads: Arc<tokio::sync::Mutex<HashMap<u64, CancellationToken>>>,
    pub active_generic_downloads:
        Arc<tokio::sync::Mutex<HashMap<u64, (String, CancellationToken)>>>,
    pub registry: core::registry::PlatformRegistry,
    pub download_queue: Arc<tokio::sync::Mutex<core::queue::DownloadQueue>>,
    pub torrent_session: Arc<tokio::sync::Mutex<Option<Arc<librqbit::Session>>>>,
    pub active_p2p_sends: ActiveP2pSends,
    pub frontend_ready: Arc<tokio::sync::Mutex<bool>>,
    pub pending_external_events: Arc<tokio::sync::Mutex<Vec<external_url::ExternalUrlEvent>>>,
    pub profile: Arc<profile::ProfileManager>,
    pub llm: Arc<llm_manager::LlmManager>,
}

// WHY: one MCP call polls very large futures; the default 2 MB worker stack overflows and takes the whole app down.
const WORKER_STACK_BYTES: usize = 8 << 20;

fn use_roomy_worker_threads() {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    let built = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("omniget-worker")
        .thread_stack_size(WORKER_STACK_BYTES)
        .build();
    match built {
        Ok(runtime) => {
            let handle = RUNTIME.get_or_init(|| runtime).handle().clone();
            tauri::async_runtime::set(handle);
        }
        Err(e) => tracing::warn!("[startup] keeping the default worker threads: {e}"),
    }
}

fn launched_hidden(app: &tauri::AppHandle) -> bool {
    let s = storage::config::load_settings(app);
    let args: Vec<String> = std::env::args().collect();
    omniget_core::core::app_launch::starts_hidden(&args, s.start_minimized)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    canvas::diagnostics::init_tracing();
    startup_log::install();
    use_roomy_worker_threads();

    tracing::info!(
        "{}",
        core::portable::startup_banner(
            env!("CARGO_PKG_VERSION"),
            std::process::id(),
            std::env::var("OMNIGET_PORTABLE").ok().as_deref() == Some("1"),
            core::paths::app_data_dir().as_deref(),
        )
    );
    #[cfg(debug_assertions)]
    if std::env::var("OMNIGET_DEV_PROFILE").ok().as_deref() == Some("1") {
        tracing::info!(
            "[dev] debug build: using the dev profile at {} instead of the installed app's; set {}=1 to use the real one",
            core::paths::app_data_dir()
                .map(|d| d.display().to_string())
                .unwrap_or_default(),
            core::paths::DEV_REAL_PROFILE_ENV
        );
    }

    let mut registry = core::registry::PlatformRegistry::new();
    registry.register(Arc::new(platforms::gallerydl::GalleryDlDownloader::new()));
    registry.register(Arc::new(omniget_core::platforms::InstagramDownloader::new()));
    registry.register(Arc::new(omniget_core::platforms::ThreadsDownloader::new()));
    registry.register(Arc::new(omniget_core::platforms::PinterestDownloader::new()));
    registry.register(Arc::new(omniget_core::platforms::TikTokDownloader::new()));
    registry.register(Arc::new(omniget_core::platforms::TwitterDownloader::new()));
    registry.register(Arc::new(
        omniget_core::platforms::TwitchClipsDownloader::new(),
    ));
    registry.register(Arc::new(omniget_core::platforms::BlueskyDownloader::new()));
    registry.register(Arc::new(omniget_core::platforms::RedditDownloader::new()));
    registry.register(Arc::new(omniget_core::platforms::YouTubeDownloader::new()));
    registry.register(Arc::new(omniget_core::platforms::VimeoDownloader::new()));
    registry.register(Arc::new(omniget_core::platforms::BilibiliDownloader::new()));
    registry.register(Arc::new(omniget_core::platforms::DouyinDownloader::new()));
    let torrent_session: Arc<tokio::sync::Mutex<Option<Arc<librqbit::Session>>>> =
        Arc::new(tokio::sync::Mutex::new(None));
    registry.register(Arc::new(platforms::magnet::MagnetDownloader::new(
        torrent_session.clone(),
    )));
    registry.register(Arc::new(omniget_core::platforms::P2pDownloader::new()));
    registry.register(Arc::new(omniget_core::platforms::ArxivDownloader::new()));
    registry.register(Arc::new(
        omniget_core::platforms::HuggingFaceDownloader::new(),
    ));
    registry.register(Arc::new(
        omniget_core::platforms::GitHubReleaseDownloader::new(),
    ));
    registry.register(Arc::new(omniget_core::platforms::FtpDownloader::new()));
    registry.register(Arc::new(
        omniget_core::platforms::DirectFileDownloader::new(),
    ));
    registry.register(Arc::new(
        omniget_core::platforms::generic_ytdlp::GenericYtdlpDownloader::new(),
    ));

    let state = AppState {
        active_downloads: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        active_generic_downloads: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        registry,
        download_queue: Arc::new(tokio::sync::Mutex::new(core::queue::DownloadQueue::new(2))),
        torrent_session,
        active_p2p_sends: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        frontend_ready: Arc::new(tokio::sync::Mutex::new(false)),
        pending_external_events: Arc::new(tokio::sync::Mutex::new(Vec::new())),
        profile: Arc::new(profile::ProfileManager::new()),
        llm: Arc::new(llm_manager::LlmManager::new()),
    };

    let second_profile = core::portable::runs_on_second_profile();
    let builder = tauri::Builder::default();
    let builder = if second_profile {
        builder
    } else {
        #[cfg(windows)]
        startup_log::leave_if_first_copy_is_stuck("wtf.tonho.omniget");
        builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(link) = argv.iter().find(|a| a.starts_with("omniget://canvas")) {
                crate::canvas::spotlight::open_link(app, link);
                return;
            }
            if argv.iter().any(|a| external_url::is_wake_link(a)) {
                return;
            }
            if let Some(url) =
                external_url::find_external_url_arg(argv.iter().skip(1).map(|arg| arg.as_str()))
            {
                let app_handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) =
                        external_url::handle_external_url(&app_handle, url, "command-line").await
                    {
                        tracing::warn!(
                            "Failed to handle external URL from second instance: {}",
                            error
                        );
                    }
                });
            } else if !argv
                .iter()
                .any(|a| a == omniget_core::core::app_launch::BACKGROUND_FLAG)
            {
                tray::show_window(app);
            }
        }))
    };
    let builder = builder
        .manage(state)
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init());
    let builder = if omniget_core::core::dependencies::is_flatpak() {
        builder
    } else {
        builder.plugin(tauri_plugin_updater::Builder::new().build())
    };
    builder
        .plugin(tauri_plugin_process::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    let pressed =
                        event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed;
                    if pressed {
                        hotkey::on_hotkey_pressed(app, shortcut);
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![omniget_core::core::app_launch::AUTOSTART_FLAG]),
        ))
        .setup(setup_app)
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                api.prevent_close();
                let s = storage::config::load_settings(window.app_handle());
                if s.exit_on_close && !s.run_in_background {
                    tray::request_quit(window.app_handle());
                } else if cfg!(windows) && window.app_handle().tray_by_id("main-tray").is_none() {
                    let _ = window.minimize();
                } else {
                    let _ = window.hide();
                }
            }
            _ => {}
        })
        .invoke_handler(handlers::invoke_handler())
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(on_run_event);
}
#[inline(never)]
fn setup_app(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    startup_log::opening();
    crate::agentkit_boot::spawn_ensure_shim();
    crate::pty::manager().bind(app.handle());
    crate::canvas::chat::bind(app.handle());
    crate::portal::bind(app.handle());
    crate::canvas::routines::start(app.handle());
    crate::commands::phonechat::boot(app.handle().clone());
    crate::commands::social::schedule::boot(app.handle().clone());
    crate::canvas::companion::start(app.handle());
    crate::canvas::power::start(app.handle());
    crate::canvas::generate::start(app.handle());
    let _ = crate::canvas::artifacts_http::ensure();
    crate::canvas::spotlight::start();
    crate::link::boot(app.handle().clone());
    tauri::async_runtime::spawn(crate::local_bridge_remote::boot(app.handle().clone()));
    tauri::async_runtime::spawn(crate::local_bridge::phone::boot(app.handle().clone()));
    omniget_core::core::secrets::install(std::sync::Arc::new(secrets::AppSecretStore));
    omniget_app_hooks::install(&DesktopAppHooks);
    ensure_tool_providers();
    crate::llm_audit::boot(app.handle());
    crate::llm_budget::boot(app.handle());
    crate::job_workflow::boot();

    // WHY: the main window is built here, not in tauri.conf.json, because only here can it get .data_directory() for WebView2 (issue #195).
    {
        #[cfg_attr(not(any(windows, target_os = "linux")), allow(unused_mut))]
        let mut builder =
            tauri::WebviewWindowBuilder::from_config(app.handle(), &app.config().app.windows[0])?;

        #[cfg(any(windows, target_os = "linux"))]
        let webview_dir = core::portable::portable_webview_dir_from_env()
            .or_else(core::portable::second_profile_webview_dir);
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(webview_dir) = webview_dir {
            if let Err(e) = std::fs::create_dir_all(&webview_dir) {
                tracing::warn!(
                    "[portable] could not create {}: {}; WebView2 will use the default folder",
                    webview_dir.display(),
                    e
                );
            } else {
                tracing::info!("[portable] WebView2 pointed at {}", webview_dir.display());
                builder = builder.data_directory(webview_dir);
            }
        }

        #[cfg(target_os = "macos")]
        if core::portable::portable_webview_dir_from_env().is_some() {
            tracing::warn!(
                "[portable] on macOS the WebView keeps its data in ~/Library even in portable \
                 mode; wry does not allow redirecting it. See github.com/tonhowtf/omniget/issues/227"
            );
        }

        let builder = builder.visible(!launched_hidden(app.handle()));
        builder.build()?;

        tracing::info!("[startup] main window created");
    }

    if let Ok(raw) = std::env::var("OMNIGET_SMOKE_EXIT_MS") {
        if let Ok(ms) = raw.trim().parse::<u64>() {
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(ms));
                tracing::info!("[startup] smoke mode: exiting cleanly");
                handle.exit(0);
            });
        }
    }

    if commands::pet::load_prefs().enabled {
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            if let Err(error) = commands::pet::pet_open(handle).await {
                tracing::warn!("pet window did not reopen: {error}");
            }
        });
    }

    limits_strip::commands::restore(app.handle());

    {
        let handle = app.handle().clone();
        omniget_core::platforms::bilibili::notify::set_emitter(Box::new(
            move |event: &str, payload: serde_json::Value| {
                use tauri::Emitter;
                let _ = handle.emit(event, payload);
            },
        ));
    }
    let settings = storage::settings_repository::global().settings();
    core::http_client::init_proxy(settings.proxy.clone());
    omniget_core::core::bandwidth_limiter::set_global_limit_str(&settings.download.speed_limit);
    core::http_fetcher::set_global_max_concurrent_segments(
        settings.advanced.max_concurrent_segments as usize,
    );
    omniget_core::platforms::cookie_provider::set_cookie_provider(Arc::new(DesktopCookieProvider));
    omniget_core::platforms::bilibili::set_runtime_provider(Arc::new(
        DesktopBilibiliRuntimeProvider,
    ));
    core::ytdlp::set_per_domain_cookie_fn(|url| {
        let parsed = url::Url::parse(url).ok()?;
        let host = parsed.host_str()?;
        let root = crate::cookies::root_domain_of(host);
        if root.is_empty() {
            return None;
        }
        let slug = omniget_core::core::log_hook::current_cookie_slug();
        let path = crate::cookies::account_path_for_consumer(&root, slug.as_deref())?;
        crate::cookies::touch_last_used(&root, slug.as_deref().unwrap_or("_default"));
        Some(path)
    });
    core::ytdlp::set_managed_cookies_only_fn(|| {
        storage::settings_repository::global()
            .settings()
            .download
            .always_use_managed_cookies
    });
    core::ytdlp::set_global_cookie_file_fn(|| {
        let s = storage::settings_repository::global().settings();
        let cf = s.download.cookie_file.clone();
        if !cf.is_empty() && std::path::Path::new(&cf).exists() {
            Some(cf)
        } else {
            None
        }
    });
    core::ytdlp::set_cookies_from_browser_fn(|| {
        storage::settings_repository::global()
            .settings()
            .advanced
            .cookies_from_browser
    });
    core::ytdlp::set_manual_cookie_header_fn(|| {
        storage::settings_repository::global()
            .settings()
            .advanced
            .twitter_manual_cookie
    });
    core::ytdlp::set_ext_referer_fn(|url| {
        extension_storage::read_extension_metadata(url).and_then(|m| m.referer)
    });
    core::ytdlp::set_include_auto_subs_fn(|| {
        storage::settings_repository::global()
            .settings()
            .download
            .include_auto_subtitles
    });
    core::ytdlp::set_caption_locale_fn(|| {
        let s = storage::settings_repository::global().settings();
        let locale = s.download.caption_locale.trim().to_string();
        if locale.is_empty() || locale.eq_ignore_ascii_case("auto") {
            let lang = s.appearance.language.trim().to_string();
            if lang.is_empty() {
                "en".to_string()
            } else {
                lang
            }
        } else {
            locale
        }
    });
    core::ytdlp::set_download_subtitles_fn(|| {
        storage::settings_repository::global()
            .settings()
            .download
            .download_subtitles
    });
    core::ytdlp::set_keep_vtt_fn(|| {
        storage::settings_repository::global()
            .settings()
            .download
            .keep_vtt
    });
    core::ytdlp::set_ytdlp_nightly_fn(|| {
        storage::settings_repository::global()
            .settings()
            .advanced
            .ytdlp_nightly
    });
    core::ytdlp::set_translate_metadata_fn(|| {
        let s = storage::settings_repository::global().settings();
        if s.download.translate_metadata {
            let lang = s.appearance.language.trim();
            if lang.is_empty() {
                None
            } else {
                Some(lang.to_string())
            }
        } else {
            None
        }
    });
    core::ytdlp::set_sponsorblock_fn(|| {
        storage::settings_repository::global()
            .settings()
            .download
            .youtube_sponsorblock
    });
    core::ytdlp::set_sponsorblock_mode_fn(|| {
        storage::settings_repository::global()
            .settings()
            .download
            .sponsorblock_mode
    });
    core::ytdlp::set_sponsorblock_categories_fn(|| {
        storage::settings_repository::global()
            .settings()
            .download
            .sponsorblock_categories
    });
    core::ytdlp::set_split_chapters_fn(|| {
        storage::settings_repository::global()
            .settings()
            .download
            .split_by_chapters
    });
    core::ytdlp::set_embed_metadata_fn(|| {
        storage::settings_repository::global()
            .settings()
            .download
            .embed_metadata
    });
    core::ytdlp::set_embed_thumbnail_fn(|| {
        storage::settings_repository::global()
            .settings()
            .download
            .embed_thumbnail
    });
    core::ytdlp::set_compatible_video_fn(|| {
        storage::settings_repository::global()
            .settings()
            .download
            .video_compatibility
            == "compatible"
    });
    core::ytdlp::set_speed_limit_fn(|| {
        let v = storage::settings_repository::global()
            .settings()
            .download
            .speed_limit;
        let t = v.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    });
    core::ytdlp::set_live_from_start_fn(|| {
        storage::settings_repository::global()
            .settings()
            .download
            .live_from_start
    });
    core::ytdlp::set_insecure_tls_fn(|| {
        storage::settings_repository::global()
            .settings()
            .advanced
            .insecure_tls
    });
    core::ytdlp::set_concurrent_fragments_fn(|| {
        storage::settings_repository::global()
            .settings()
            .advanced
            .concurrent_fragments
    });
    core::ytdlp::set_user_agent_fn(|| {
        let v = storage::settings_repository::global()
            .settings()
            .advanced
            .user_agent;
        let t = v.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    });
    {
        let cookie_app = app.handle().clone();
        core::ytdlp::set_cookie_error_sink(move || {
            let _ = tauri::Emitter::emit(&cookie_app, "cookie-error", true);
        });
    }
    {
        if core::download_journal::init().is_err() {
            tracing::warn!("download journal unavailable; evidence persistence is incomplete");
        }
        let app_handle = app.handle().clone();
        omniget_core::core::log_hook::set_log_sink(std::sync::Arc::new(move |id, line| {
            let line = core::flight_recorder::redact(line);
            let should_emit = core::download_log::push_line(id, &line);
            if should_emit {
                let _ = tauri::Emitter::emit(
                    &app_handle,
                    "download-log-update",
                    serde_json::json!({ "id": id, "line": line }),
                );
            }
        }));
    }
    core::recovery::init_from_disk();
    core::queue_history::init_from_disk();
    std::thread::spawn(omniget_core::core::secrets::forget_removed_meetings_credentials);
    core::channels::init_from_disk();
    core::channel_poller::start(app.handle().clone());
    if let Some(dir) = crate::core::paths::app_data_dir() {
        omniget_core::core::tube::innertube::set_clients_override(
            dir.join("tube").join("clients.json"),
        );
    }
    commands::tube::account::spawn_session_refresh(app.handle().clone());
    commands::tube::autodl::spawn_poller(app.handle().clone());
    core::queue::start_scheduler(app.handle().clone());
    commands::league::start_background(app.handle().clone());
    commands::telegram::install(app.handle());
    commands::washmybelly::start_background(app.handle().clone());
    commands::global_dl::start_background(app.handle().clone());
    {
        let app_handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            let state = app_handle.state::<AppState>();
            let snapshot = {
                let mut q = state.download_queue.lock().await;
                q.hydrate_from_history();
                q.get_state()
            };
            if !snapshot.is_empty() {
                core::queue::emit_queue_state_from_state(&app_handle, snapshot);
            }
        });
    }
    {
        let pending = core::recovery::list();
        if !pending.is_empty() {
            let app_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                let _ = tauri::Emitter::emit(
                    &app_handle,
                    "recovery-available",
                    serde_json::json!({ "count": pending.len() }),
                );
            });
        }
    }
    {
        let app_handle = app.handle().clone();
        app.deep_link().on_open_url(move |event| {
            for url in event.urls() {
                let raw = url.to_string();
                let handle = app_handle.clone();
                if crate::canvas::spotlight::open_link(&handle, &raw) {
                    continue;
                }
                if external_url::is_wake_link(&raw) {
                    continue;
                }
                if raw.starts_with("omniget://watch") {
                    use tauri::Emitter;
                    let q: std::collections::HashMap<String, String> =
                        url.query_pairs().into_owned().collect();
                    crate::tray::show_window(&handle);
                    let _ = handle.emit(
                        "video-deep-link",
                        serde_json::json!({
                            "key": q.get("key").cloned().unwrap_or_default(),
                            "t": q.get("t").and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0),
                        }),
                    );
                    continue;
                }
                tauri::async_runtime::spawn(async move {
                    if let Err(error) =
                        external_url::handle_external_url(&handle, raw, "deep-link").await
                    {
                        tracing::warn!("Failed to handle deep-link URL: {}", error);
                    }
                });
            }
        });
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    if !core::portable::runs_on_second_profile() {
        if let Err(error) = app.deep_link().register_all() {
            tracing::warn!("Failed to register omniget:// scheme: {}", error);
        }
    }
    tray::setup(app.handle())?;
    usage_tray::setup(app.handle());
    quick_panel::setup(app.handle());
    hotkey::register_from_settings(app.handle());
    commands::dictation::init(app.handle());
    storage::settings_effects::install(app.handle().clone());

    extension_storage::cleanup_legacy_native_messaging();

    if !cookies::storage::has_been_migrated() {
        match cookies::migrate_legacy_if_needed() {
            Ok(_) => {
                let legacy = extension_storage::extension_cookie_file_path();
                if legacy.exists() {
                    if let Err(err) = std::fs::remove_file(&legacy) {
                        tracing::warn!(
                            "cookies: failed to remove legacy file {}: {}",
                            legacy.display(),
                            err
                        );
                    }
                }
            }
            Err(err) => tracing::warn!("cookies: legacy migration skipped: {err}"),
        }
    } else {
        let legacy = extension_storage::extension_cookie_file_path();
        if legacy.exists() {
            if let Err(err) = std::fs::remove_file(&legacy) {
                tracing::warn!(
                    "cookies: failed to remove stale legacy file {}: {}",
                    legacy.display(),
                    err
                );
            }
        }
    }

    {
        let app_handle = app.handle().clone();
        let aria2_enabled = settings.bridge.aria2_rpc_enabled;
        let aria2_port = settings.bridge.aria2_rpc_port;
        let mut aria2_secret = settings.bridge.aria2_rpc_secret.clone();
        if aria2_enabled && aria2_secret.trim().is_empty() {
            let generated = local_bridge::generate_token();
            omniget_core::core::llm::cli_runtime::session::register_secret_value(&generated);
            match storage::config::update_settings(&app_handle, |s| {
                if s.bridge.aria2_rpc_secret.trim().is_empty() {
                    s.bridge.aria2_rpc_secret = generated.clone();
                }
            }) {
                Ok(updated) => aria2_secret = updated.bridge.aria2_rpc_secret,
                Err(err) => {
                    tracing::warn!("[aria2-rpc] failed to persist auto-generated secret: {err}");
                    aria2_secret = generated;
                }
            }
        }
        tauri::async_runtime::spawn(async move {
            local_bridge::spawn(app_handle.clone()).await;
            if aria2_enabled {
                local_bridge::aria2_rpc::sync(&app_handle, aria2_enabled, aria2_port, aria2_secret)
                    .await;
            }
            jobs::boot(&app_handle);
            company::boot(&app_handle);
        });
    }
    tauri::async_runtime::spawn(async {
        if let Err(e) = core::ytdlp::ensure_ytdlp().await {
            tracing::warn!("yt-dlp not available at startup: {}", e);
        }
        core::dependencies::ensure_js_runtime().await;
        let _ = omniget_core::core::blocking::spawn_blocking(
            core::ytdlp::cleanup_stale_pyinstaller_dirs,
        )
        .await;
        tokio::time::sleep(std::time::Duration::from_secs(45)).await;
        for _ in 0..12 {
            let Some(ytdlp) = core::ytdlp::find_ytdlp_cached().await else {
                break;
            };
            match core::ytdlp::check_ytdlp_update_detailed(&ytdlp).await {
                Ok(core::ytdlp::UpdateCheck::Updated) => {
                    tracing::info!("yt-dlp updated successfully");
                    break;
                }
                Ok(core::ytdlp::UpdateCheck::UpToDate)
                | Ok(core::ytdlp::UpdateCheck::AlreadyChecked) => {
                    tracing::debug!("yt-dlp already up to date");
                    break;
                }
                Ok(core::ytdlp::UpdateCheck::Busy) => {
                    tracing::debug!("yt-dlp update check deferred: downloads running");
                    tokio::time::sleep(std::time::Duration::from_secs(300)).await;
                }
                Err(e) => {
                    tracing::warn!("yt-dlp update check failed: {}", e);
                    break;
                }
            }
        }
    });

    if let Some(url) = external_url::find_external_url_arg(std::env::args().skip(1)) {
        let app_handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            if let Err(error) =
                external_url::handle_external_url(&app_handle, url, "command-line").await
            {
                tracing::warn!("Failed to handle startup external URL: {}", error);
            }
        });
    }

    crate::commands::autostart::sync_at_startup(
        app.handle(),
        crate::commands::settings::autostart_wanted(&storage::config::load_settings(app.handle())),
    );

    use omniget_core::core::app_launch::{startup_visibility, StartupVisibility};
    let args: Vec<String> = std::env::args().collect();
    let tray_available = !cfg!(windows) || app.tray_by_id("main-tray").is_some();
    let visibility = startup_visibility(&args, settings.start_minimized, tray_available);
    let hidden = visibility == StartupVisibility::Hidden;
    if visibility == StartupVisibility::Minimized {
        if let Some(window) = app.get_webview_window("main") {
            if let Err(error) = window.show().and_then(|_| window.minimize()) {
                tracing::warn!("[startup] could not minimize to the taskbar: {error}");
            }
        }
    }
    if hidden {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.hide();
        }
        let has = |flag: &str| args.iter().any(|a| a == flag);
        crate::llm_audit::app_started_hidden(
            if has(omniget_core::core::app_launch::BACKGROUND_FLAG) {
                "cli"
            } else if has(omniget_core::core::app_launch::AUTOSTART_FLAG) {
                "login"
            } else {
                "tray"
            },
        );
    }
    if let Some(dir) = omniget_core::core::paths::app_data_dir() {
        if let Some(launch) = omniget_core::core::app_launch::current(hidden) {
            if let Err(e) = omniget_core::core::app_launch::record_in(&dir, &launch) {
                tracing::warn!("[startup] app-launch.json: {e}");
            }
        }
    }

    Ok(())
}

async fn stop_torrents_on_exit(
    session_mutex: &tokio::sync::Mutex<Option<Arc<librqbit::Session>>>,
    budget: std::time::Duration,
) -> Result<(), tokio::time::error::Elapsed> {
    tokio::time::timeout(budget, async {
        let session = session_mutex.lock().await.clone();
        if let Some(session) = session {
            session.stop().await;
            tracing::info!("torrent session stopped cleanly");
        }
    })
    .await
}

#[tokio::test]
async fn torrent_shutdown_budget_includes_waiting_for_the_session() {
    use std::time::Duration;

    let session = tokio::sync::Mutex::new(None);
    let guard = session.lock().await;
    let result = tokio::time::timeout(
        Duration::from_secs(1),
        stop_torrents_on_exit(&session, Duration::from_millis(5)),
    )
    .await;
    assert!(matches!(result, Ok(Err(_))));
    drop(guard);
    assert!(stop_torrents_on_exit(&session, Duration::from_secs(1))
        .await
        .is_ok());
}

#[inline(never)]
fn on_run_event(app_handle: &tauri::AppHandle, event: tauri::RunEvent) {
    #[cfg(target_os = "macos")]
    if let tauri::RunEvent::Reopen { .. } = &event {
        tray::show_window(app_handle);
    }
    if let tauri::RunEvent::ExitRequested { .. } = &event {
        startup_log::finished_opening();
        omniget_washmybelly::game::shutdown();
        omniget_telegram::net::mihomo::shutdown();
        crate::mcp::tunnel::shutdown();
        tauri::async_runtime::block_on(omniget_core::core::llm::local_servers::stop());
        crate::pty::manager().shutdown_all();
        crate::device::shutdown_all();
        crate::canvas::doc::flush_on_exit();
        tauri::async_runtime::block_on(crate::link::shutdown());
        tauri::async_runtime::block_on(async {
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                crate::threads_host::shutdown(),
            )
            .await;
        });
        let state = app_handle.state::<AppState>();
        if tauri::async_runtime::block_on(stop_torrents_on_exit(
            &state.torrent_session,
            std::time::Duration::from_secs(5),
        ))
        .is_err()
        {
            tracing::warn!("torrent session stop timed out after 5s; exiting anyway");
        }
        crate::core::queue::flush_on_exit(std::time::Duration::from_secs(2));
        crate::core::download_journal::flush_on_exit(std::time::Duration::from_secs(2));
    }
}

#[cfg(test)]
mod tool_table_tests {
    #[test]
    fn always_asks_matches_full_table() {
        crate::ensure_tool_providers();
        let mut from_table: Vec<&'static str> = omniget_core::core::llm::tool_table::table()
            .iter()
            .filter(|e| e.always_ask)
            .map(|e| e.name)
            .collect();
        from_table.sort_unstable();
        let mut expected = omniget_core::core::llm::tool_table::ALWAYS_ASK_TOOLS.to_vec();
        expected.sort_unstable();
        assert_eq!(from_table, expected);
    }
}
