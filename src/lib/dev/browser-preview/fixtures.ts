import defaults from "./settings-defaults.json";
import { converterDialog, converterFixtures } from "./converter";
import { paletteDialog, paletteFixtures } from "./palette";
import { brandingFixtures } from "./branding";
import { fontsDialog, fontsFixtures } from "./fonts";
import { iconsDialog, iconsFixtures } from "./icons";
import { motionDialog, motionFixtures, motionSaveDialog } from "./motion";
import { boardDialog, boardFixtures } from "./board";
import { captureDialog, captureFixtures } from "./capture";
import { studioDialog, studioFixtures, studioSaveDialog } from "./studio";
import { dictationDialog, dictationFixtures } from "./dictation";
import { componentsDialog, componentsFixtures } from "./components";
import { phonechatDialog, phonechatFixtures, phonechatSaveDialog } from "./phonechat";
import { marketFixtures, previewJobs } from "./connector-market";
import { downloadsFixtures } from "./downloads";
import { guildchatFixtures } from "./guildchat";
import { socialFixtures } from "./social";
import { pdfDialog, pdfFixtures, pdfSaveDialog } from "./pdf";
import { photosDialog, photosFixtures } from "./photos";
import { cutoutDialog, cutoutFixtures } from "./cutout";
import { stemsFixtures } from "./stems";
import { devtoolsFixtures } from "./devtools";
import { proxyPoolFixtures } from "./proxy-pool";
import { transferFixtures } from "./transfer";
import { computersDialog, computersFixtures } from "./computers";
import { researchFixtures } from "./research";
import { quickPanelFixtures } from "./quick-panel";
import { galleryFixtures } from "./gallery";

type Args = Record<string, unknown>;
type Fixture = (args: Args) => unknown;
type Json = Record<string, unknown>;

const STORAGE_KEY = "omniget.preview.settings";

function initialSettings(): Json {
  const seed = structuredClone(defaults) as unknown as Json;
  const appearance = seed.appearance as Json;
  appearance.language = navigator.language.toLowerCase().startsWith("pt") ? "pt" : "en";
  (seed.download as Json).default_output_dir = "/preview/Downloads";
  return { ...seed, schema_version: 3, onboarding_completed: true, legal_acknowledged: true };
}

function loadSettings(): Json {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    if (stored) return JSON.parse(stored) as Json;
  } catch {
    localStorage.removeItem(STORAGE_KEY);
  }
  return initialSettings();
}

let settings = loadSettings();
let revision = 1;
let previewChatLastId = 3;
const previewChatMessages = [
  { id: 1, t: "2026-11-26 17:10", name: "amber-kite", text: "Has anyone connected Claude Code over MCP yet?", author: false, idea: false },
  { id: 2, t: "2026-11-26 17:12", name: "tonhowtf", text: "Yes, open Settings -> AI & agents -> Connect to other apps and paste the one-liner.", author: true, idea: false },
  { id: 3, t: "2026-11-26 17:15", name: "quiet-owl", text: "Support Bilibili multi-language subtitles\nWould love to pick both zh and en subtitle tracks automatically.", author: false, idea: true },
];

function merge(target: Json, patch: Json) {
  for (const [key, value] of Object.entries(patch)) {
    if (key === "__proto__" || key === "constructor" || key === "prototype") continue;
    const current = target[key];
    if (value && typeof value === "object" && !Array.isArray(value) && current && typeof current === "object") {
      merge(current as Json, value as Json);
    } else {
      target[key] = value;
    }
  }
}

function snapshot() {
  return {
    settings: structuredClone(settings),
    revision: String(revision),
    loadStatus: { kind: "loaded" },
    applied: true,
    pendingEffects: [],
    fieldErrors: [],
  };
}

function commit() {
  revision += 1;
  localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
  return snapshot();
}

const empty = () => null;

const PREVIEW_WORKSPACE = {
  id: "preview",
  name: "Home",
  activeFloorId: "main",
  floors: [{ id: "main", name: "Main" }],
};

const CANVAS_DEMO_KEY = "omniget.preview.canvasDemo";

function canvasDemo(): string | null {
  return localStorage.getItem(CANVAS_DEMO_KEY);
}

function approvalsDemo(): string | null {
  return localStorage.getItem("omniget.preview.approvals");
}

const DEMO_NODES = [
  { id: "demo-a", kind: "terminal", x: 80, y: 80, w: 460, h: 300, z: 1, title: "Reviewer", data: { agent: "claude" } },
  { id: "demo-b", kind: "terminal", x: 580, y: 80, w: 640, h: 300, z: 2, title: "Builder", data: { agent: "claude", command: "claude --dangerously-skip-permissions" } },
  { id: "demo-c", kind: "terminal", x: 80, y: 420, w: 460, h: 300, z: 3, title: "Docs", data: { agent: "codex", command: "codex --full-auto" } },
];

function demoInbox() {
  const now = Date.now();
  const row = (nodeId: string, name: string, reason: string, minutes: number) => ({
    nodeId,
    name,
    workspaceId: "preview",
    floorId: "main",
    reason,
    sinceMs: now - minutes * 60000,
  });
  return [row("demo-c", "Docs", "review", 14), row("demo-a", "Reviewer", "permission", 2), row("demo-b", "Builder", "stuck", 9)];
}

function demoBudget() {
  const paused = canvasDemo() === "paused";
  return {
    policies: [
      {
        id: "bp_demo",
        scope: "global",
        metric: "usd",
        window: "day",
        amount: 5,
        warn_pct: 80,
        hard_stop: true,
        enabled: true,
        observed: paused ? 5.02 : 4.3,
        source: "ledger",
        incident: paused ? { id: "bi_demo", state: "paused", observed: 5.02, limit: 5 } : null,
      },
    ],
    incidents: [],
  };
}

const reconnectRequired = localStorage.getItem("omniget.preview.mcpReconnect") === "1";
const previewMcpUrl = "http://127.0.0.1:47729/mcp";
const previewClients = new Map<string, { id: string; name: string; scopes: string[] }>();
let previewAccess = {
  access: { enabled: true, open: false, askFirst: false, disabledScopes: [], disabledAreas: [], reconnectRequired },
  reconnectRequired,
  configUnavailable: false,
  scopes: ["discover", "enqueue", "history"],
  areas: [{ area: "downloads", commands: 3 }],
};

export const fixtures: Record<string, Fixture> = {
  settings_get_v3: snapshot,
  settings_patch_v3: ({ request }) => {
    merge(settings, ((request as Json | undefined)?.patch ?? {}) as Json);
    return commit();
  },
  settings_reset_v3: () => {
    settings = initialSettings();
    return commit();
  },

  settings_import_appearance_v3: () => ({ outcome: "already_imported", snapshot: snapshot() }),
  mark_onboarding_complete: () => {
    settings.onboarding_completed = true;
    commit();
    return null;
  },

  sync_tray_strings: empty,
  usage_tray_sync_strings: empty,
  sync_llm_prompts: empty,
  sync_llm_notify_strings: empty,
  sync_channels_tray: empty,
  native_agent_register: empty,
  llm_ui_focus: empty,
  usage_tray_resize: empty,

  check_ytdlp_available: () => true,
  check_dependencies: () => [
    { name: "yt-dlp", installed: true, version: "2026.12.06", source: "managed", path: "/preview/bin/yt-dlp", outdated: false },
    { name: "FFmpeg", installed: true, version: "8.0", source: "managed", path: "/preview/bin/ffmpeg", outdated: false },
  ],
  validate_output_path: () => ({ limit: 260, current: 40, reserve: 40, ok: true }),
  cookies_list: () => ({ registry: { buckets: {} }, cookies_dir: "/preview/cookies" }),
  video_status: () => ({
    server: { port: 0, token: "" },
    roots: [],
    counts: { movies: 0, shows: 0, courses: 0, videos: 0 },
    scanning: false,
    ffmpeg: true,
  }),
  music_status: () => ({
    port: 0,
    token: "",
    roots: [],
    track_count: 0,
    scanning: false,
    ffmpeg: true,
    download_dir: "/preview/Music",
    analysis: [0, 0, false],
  }),
  read_status: () => ({
    port: 0,
    token: "",
    roots: [],
    book_count: 0,
    series_count: 0,
    scanning: false,
    download_dir: "/preview/Books",
    share: { enabled: false },
    share_running: false,
    share_port: null,
  }),
  tube_status: () => ({ account: { logged_in: false }, server: "", ytdlp: true, ffmpeg: true }),
  tube_home: () => ({ chips: [], shelves: [] }),
  washmybelly_capabilities: () => ({ os: "macos", modules: [] }),
  gd_status: () => ({
    browser: { open: false, mode: "embedded", installed: [], tabs: [] },
    connectors: [
      { manifest: { id: "hotmart", name: "Hotmart", version: "0.1.4", domains: ["hotmart.com"] }, dir: "/preview/connectors/hotmart", dev: false },
      { manifest: { id: "udemy", name: "Udemy", version: "0.2.0", domains: ["udemy.com"] }, dir: "/preview/connectors/udemy", dev: false },
      { manifest: { id: "bunkr", name: "Bunkr", version: "0.1.0", domains: ["bunkr.cr"] }, dir: "/preview/connectors/bunkr", dev: false },
    ],
    invalid_connectors: [],
    jobs: [...previewJobs],
    out_dir: "/preview/Downloads",
  }),
  gd_sniffed: () => [],
  ...marketFixtures,
  gd_session_status: ({ connectorId }) => {
    const id = String(connectorId ?? "");
    const mode = new URLSearchParams(location.search).get("session") ?? "";
    if (mode === "signed-out") {
      return {
        signed_in: false,
        source: "none",
        hint: "",
        domain: id === "udemy" ? "udemy.com" : id === "hotmart" ? "hotmart.com" : `${id}.com`,
      };
    }
    return {
      signed_in: id === "udemy" || id === "hotmart",
      source: id === "udemy" ? "browser" : id === "hotmart" ? "extension" : "none",
      hint: id === "udemy" ? "Chrome" : id === "hotmart" ? "Browser extension" : "",
      domain: id === "udemy" ? "udemy.com" : id === "hotmart" ? "hotmart.com" : `${id}.com`,
    };
  },
  gd_sync_cookies: () => 4,
  gd_import_cookie_text: () => 3,
  gd_browser_sources: () => ({
    sources: [
      {
        id: "chrome",
        name: "Google Chrome",
        running: false,
        profiles: [{ dir: "Default", name: "Default", email: "student@example.com" }],
      },
      {
        id: "firefox",
        name: "Firefox",
        running: false,
        profiles: [{ dir: "default-release", name: "Default", email: null }],
      },
    ],
    imported: null,
  }),
  gd_browser_import: ({ source, profile }) => ({
    from: String(source ?? "Chrome"),
    profile: String(profile ?? "Default"),
  }),
  browser_extension_status: () => [
    { browser: "chrome", supported: true, bundled_version: "1.0.4", installable: true, install_hint_key: "chrome", store_url: null },
    { browser: "firefox", supported: true, bundled_version: "1.0.4", installable: true, install_hint_key: "firefox", store_url: null },
  ],
  browser_extension_export: ({ browser }) => ({
    path: `/preview/extensions/${String(browser ?? "chrome")}`,
    version: "1.0.4",
    browser: String(browser ?? "chrome"),
  }),
  browser_extension_open_folder: () => null,
  get_bridge_info: () => ({
    enabled: true,
    port: 47729,
    token: "preview-bridge-token",
    url: "http://127.0.0.1:47729",
  }),
  bridge_open_pairing: () => ({ ok: true, window_secs: 120, enabled: true }),
  gd_find: (args) => {
    const url = String(args.url ?? "");
    const mode = new URLSearchParams(location.search).get("market") ?? "";
    if (mode === "auth-error") {
      throw `resolve: Error: Not signed in. Sign in in the browser, then try again. (${url})`;
    }
    if (mode === "cloudflare") {
      return {
        connector: "udemy",
        ms: 180,
        items: 0,
        drm: 0,
        logs: ["preview: cloudflare challenge"],
        fallback_reason: "cloudflare_blocked",
        suggested_connector: "udemy",
        images_only: false,
        tree: { id: "root", title: "Udemy", kind: "folder", children: [] },
      };
    }
    if (mode === "images-only") {
      return {
        connector: null,
        ms: 210,
        items: 2,
        drm: 0,
        logs: ["preview: images only fallback"],
        fallback_reason: "images_only",
        suggested_connector: null,
        images_only: true,
        tree: {
          id: "root",
          title: "Page",
          kind: "folder",
          children: [
            { id: "img-1", title: "Banner.jpg", kind: "image", source: { format: "direct", url: "https://example.com/banner.jpg" } },
            { id: "img-2", title: "Cover.jpg", kind: "image", source: { format: "direct", url: "https://example.com/cover.jpg" } },
          ],
        },
      };
    }
    if (/udemy\.com\/(home\/my-courses|my-courses|$)/i.test(url)) {
      return {
        connector: "udemy",
        ms: 340,
        items: 2,
        drm: 0,
        logs: [`preview: lazy udemy library for ${url}`],
        fallback_reason: null,
        suggested_connector: null,
        images_only: false,
        tree: {
          id: "udemy-library",
          title: "My Udemy Courses",
          kind: "folder",
          children: [
            {
              id: "u-course-1",
              title: "Rust Systems Programming & Async Tokio",
              kind: "folder",
              note: "48 lectures",
              origin: "https://www.udemy.com/course/rust-systems-tokio/",
            },
            {
              id: "u-course-2",
              title: "Svelte 5 & Desktop Apps with Tauri 2",
              kind: "folder",
              note: "32 lectures",
              origin: "https://www.udemy.com/course/svelte-5-tauri-2/",
            },
          ],
        },
      };
    }
    const base = marketFixtures.gd_find(args) as Record<string, unknown>;
    return {
      ...base,
      fallback_reason: null,
      suggested_connector: null,
      images_only: false,
    };
  },
  ...downloadsFixtures,
  roadmap_get: () => ({
    updated: "2026-11-26",
    next_version: "1.0.2",
    board: "https://getomniget.com/contact#roadmap",
    columns: ["backlog", "todo", "progress", "done", "wontfix"],
    items: [
      { key: "OMNI-45", title: "Online radio goes silent after two seconds on Windows", status: "progress", type: "bug", priority: "high", area: "windows", created: "2026-11-01", updated: "2026-11-26", url: "https://getomniget.com/contact#t-radio_silent", issue: "https://github.com/tonhowtf/omniget/issues/429" },
      { key: "OMNI-24", title: "Publish on Flathub", status: "progress", type: "feature", priority: "normal", area: "linux", created: "2026-10-10", updated: "2026-11-24", url: "https://getomniget.com/contact#t-flatpak", issue: "https://github.com/tonhowtf/omniget/issues/399" },
      { key: "OMNI-11", title: "Signed installers on Windows and macOS", status: "todo", type: "task", priority: "high", area: "macos", created: "2026-10-02", updated: "2026-11-22", url: "https://getomniget.com/contact#t-signing", issue: null },
      { key: "OMNI-52", title: "Suggest roadmap ideas directly from the app", status: "todo", type: "feature", priority: "normal", area: "all", created: "2026-11-20", updated: "2026-11-26", url: "https://getomniget.com/contact#t-ideas", issue: null },
      { key: "OMNI-50", title: "Use OmniGet from a chat assistant", status: "done", type: "feature", priority: "low", area: "all", created: "2026-11-05", updated: "2026-11-05", url: "https://getomniget.com/contact#t-chatgpt", issue: null },
      { key: "OMNI-7", title: "One suite for everything", status: "wontfix", type: "feature", priority: "low", area: "all", created: "2026-09-28", updated: "2026-10-01", url: "https://getomniget.com/contact#t-suite", issue: null },
    ],
  }),
  community_chat_messages: async ({ after, wait }) => {
    const since = Number(after ?? 0);
    if (wait && since >= previewChatLastId) {
      await new Promise((r) => setTimeout(r, 6000));
    }
    const fresh = previewChatMessages.filter((m) => m.id > since);
    return {
      messages: fresh,
      last: previewChatLastId,
      frozen: false,
      gone: [],
    };
  },
  community_chat_send: ({ text, title }) => {
    previewChatLastId += 1;
    const isIdea = Boolean(title && String(title).trim());
    const body = isIdea ? `${String(title).trim()}\n${String(text ?? "").trim()}` : String(text ?? "").trim();
    previewChatMessages.push({
      id: previewChatLastId,
      t: "2026-11-26 17:20",
      name: "preview-fox",
      text: body,
      author: false,
      idea: isIdea,
    });
    return {
      ok: true,
      state: isIdea ? "idea" : "sent",
      id: previewChatLastId,
    };
  },
  community_chat_report: () => ({ ok: true, state: "reported", id: null }),
  failed_download_leftovers: () => [
    { path: "/preview/Downloads/Clip [abc].f137.mp4.part", name: "Clip [abc].f137.mp4.part", size_bytes: 52_428_800 },
    { path: "/preview/Downloads/Clip [abc].f137.mp4.ytdl", name: "Clip [abc].f137.mp4.ytdl", size_bytes: 512 },
  ],
  imported_archive_count: () => 2,
  import_ytdlp_archive: () => ({ read: 2, added: 2 }),
  export_ytdlp_archive: () => ({ written: 2, skipped: 0 }),
  expand_url_pattern: ({ pattern }) => ({
    urls: [String(pattern ?? "").replace(/\[.*?\]|\{.*?\}/g, "1"), String(pattern ?? "").replace(/\[.*?\]|\{.*?\}/g, "2")],
    total_count: 2,
    has_tokens: true,
  }),
  remote_zip_inspect: ({ url }) => ({
    url: String(url ?? ""),
    filename: "release.zip",
    total_bytes: 12_582_912,
    central_offset: 12_580_000,
    tail_offset: 12_517_376,
    entries: [
      { index: 0, path: "docs/README.md", raw_name: "docs/README.md", compressed_size: 2048, uncompressed_size: 4096, local_header_offset: 0, window_end: 2100, is_dir: false, encrypted: false },
      { index: 1, path: "bin/app.bin", raw_name: "bin/app.bin", compressed_size: 5_242_880, uncompressed_size: 10_485_760, local_header_offset: 2100, window_end: 5_245_000, is_dir: false, encrypted: false },
    ],
  }),
  remote_zip_extract: ({ outputDir }) => ({
    output_dir: String(outputDir ?? "/preview/Downloads"),
    extracted_files: ["/preview/Downloads/docs/README.md"],
    total_bytes_fetched: 2100,
    archive_total_bytes: 12_582_912,
  }),
  remote_clip_probe: () => ({ format: "mp4", duration_seconds: 180.5, total_bytes: 45_000_000 }),
  remote_clip_download: ({ outputDir, startSec, endSec }) => ({
    filePath: `${String(outputDir ?? "/preview/Downloads")}/clip_${startSec}s-${endSec}s.mp4`,
    bytesWritten: 2_500_000,
    totalBytes: 45_000_000,
    segStartTime: Number(startSec ?? 0),
    segDuration: Math.max(1, Number(endSec ?? 10) - Number(startSec ?? 0)),
  }),
  compute_download_checksum: ({ algorithm, expected }) => {
    const alg = String(algorithm ?? "sha256");
    const hash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    return {
      algorithm: alg,
      hash,
      file_size: 1048576,
      expected: expected ? String(expected) : null,
      matched: expected ? String(expected).toLowerCase().includes(hash) : null,
    };
  },
  edit_download_task: ({ requeue }) => ({ relinkedPartial: false, requeued: Boolean(requeue) }),
  torrent_update_files: () => true,
  cli_install_status: () => ({ installed: false, targetPath: "/usr/local/bin/omniget", binaryPath: "/Applications/OmniGet.app/Contents/MacOS/omniget-cli", onPath: true }),
  install_cli_to_path: () => ({ installed: true, targetPath: "/usr/local/bin/omniget", binaryPath: "/Applications/OmniGet.app/Contents/MacOS/omniget-cli", onPath: true }),
  uninstall_cli_from_path: () => ({ installed: false, targetPath: "/usr/local/bin/omniget", binaryPath: "/Applications/OmniGet.app/Contents/MacOS/omniget-cli", onPath: true }),
  get_aria2_rpc_info: () => ({
    enabled: Boolean((settings.bridge as Json | undefined)?.aria2_rpc_enabled),
    port: Number((settings.bridge as Json | undefined)?.aria2_rpc_port ?? 16800),
    secret: "preview-aria2-secret-token",
    endpoint: `http://127.0.0.1:${Number((settings.bridge as Json | undefined)?.aria2_rpc_port ?? 16800)}/jsonrpc`,
  }),
  rotate_aria2_rpc_secret: () => ({
    enabled: Boolean((settings.bridge as Json | undefined)?.aria2_rpc_enabled),
    port: Number((settings.bridge as Json | undefined)?.aria2_rpc_port ?? 16800),
    secret: "rotated-preview-aria2-secret",
    endpoint: `http://127.0.0.1:${Number((settings.bridge as Json | undefined)?.aria2_rpc_port ?? 16800)}/jsonrpc`,
  }),
  after_downloads_get: () => ({ action: null, pending: 0, saw_work: false, countdown: null }),
  after_downloads_set: ({ action }) => ({ action: action ?? null, pending: 0, saw_work: false, countdown: null }),
  detect_platform: ({ url }) => {
    const value = String(url ?? "");
    const courseMatch =
      /(?:^|\/\/)(?:[a-z0-9-]+\.)?udemy\.com\b/i.test(value) ? "udemy"
      : /(?:^|\/\/)(?:[a-z0-9-]+\.)?hotmart\.com\b/i.test(value) ? "hotmart"
      : /(?:^|\/\/)(?:www\.)?courseflix\.net\b/i.test(value) ? "courseflix"
      : null;
    if (courseMatch) {
      return {
        platform: `course:${courseMatch}`,
        supported: true,
        content_id: courseMatch,
        content_type: "course",
      };
    }
    const youtube = /youtube\.com|youtu\.be/.test(value);
    const isList = youtube && /[?&]list=/.test(value);
    return {
      platform: youtube ? "youtube" : "generic",
      supported: true,
      content_id: null,
      content_type: isList ? "playlist" : youtube ? "video" : null,
    };
  },
  get_media_formats: () => {
    const audio = (format_id: string, language: string, format_note: string) => ({
      format_id, ext: "m4a", resolution: null, width: null, height: null, fps: null,
      vcodec: "none", acodec: "mp4a.40.2", filesize: 3_400_000, tbr: 129,
      has_video: false, has_audio: true, format_note, language,
    });
    return [
      audio("140-0", "pt", "Portuguese, medium"),
      audio("140-1", "ja", "Japanese, medium"),
      audio("140-2", "ru", "Russian, medium"),
      audio("140-3", "en-US", "English (US) original (default), medium"),
      {
        format_id: "137", ext: "mp4", resolution: "1920x1080", width: 1920, height: 1080, fps: 30,
        vcodec: "avc1.640028", acodec: "none", filesize: 48_000_000, tbr: 4400,
        has_video: true, has_audio: false, format_note: "1080p", language: null,
      },
    ];
  },
  playlist_entries: () =>
    Array.from({ length: 60 }, (_, i) => ({
      index: i + 1,
      title: `Preview item ${i + 1}`,
      url: `https://www.youtube.com/watch?v=preview${i + 1}`,
    })),
  league_status: () => ({ connected: false, port: null, region: null }),
  canvas_companion_settings_get: () => ({
    enabled: false,
    minWorkSecs: 60,
    modelMode: "off",
    ollamaUrl: "",
    petBalloon: false,
    onDone: false,
    onBlocked: false,
    onFailed: false,
  }),
  canvas_companion_history: () => [],
  canvas_workspaces: () => [PREVIEW_WORKSPACE],
  canvas_load: () => ({ seq: 0, nodes: canvasDemo() ? DEMO_NODES : [], connections: [], groups: [], drawings: [] }),
  canvas_inbox: () => (canvasDemo() ? demoInbox() : []),
  canvas_checkpoints: () =>
    canvasDemo()
      ? { repository: true, items: [{ turn: 7, atMs: Date.now() - 180000 }, { turn: 6, atMs: Date.now() - 1080000 }] }
      : { repository: false, items: [] },
  canvas_checkpoint_changes: ({ turn }) => ({ turn, total: 9, files: ["src/lib/a.ts", "src/lib/b.ts", "src/routes/+page.svelte", "README.md", "package.json", "src/app.css", "src/x.ts"], truncated: false }),
  canvas_checkpoint_restore: () => ({ turn: 7, files: ["a", "b", "c", "d"], dropped_later: 0 }),
  canvas_checkpoint_undo: () => ({ turn: 1, files: ["a", "b", "c", "d"], dropped_later: 0 }),
  tool_mcp_auth_requests: () =>
    approvalsDemo() === "corner"
      ? [{ id: "auth-demo", client: "Claude Code", platform: "youtube", host: null, reason: "The video is age-restricted", created_at: Date.now() / 1000, expires_at: Date.now() / 1000 + 600 }]
      : [],
  llm_tool_asks_pending: () =>
    approvalsDemo() === "corner"
      ? [{ request_id: "req-demo", tool_call_id: "call-demo", tool: "fs_apply_patch", agent: "Reviewer", kind: "file_change", asked_ms: Date.now() - 20000, deadline_ms: null, can_always: true, preview: "src/lib/a.ts", impact: { files: 3, added: 42, removed: 7, outside: true } }]
      : [],
  tool_mcp_access_get: () => structuredClone(previewAccess),
  tool_mcp_access_set: ({ access }) => {
    const next = access as typeof previewAccess.access;
    const pending = previewAccess.reconnectRequired && next.reconnectRequired && !next.open;
    if (!pending) localStorage.removeItem("omniget.preview.mcpReconnect");
    previewAccess = {
      ...previewAccess,
      access: { ...next, enabled: previewAccess.access.enabled, reconnectRequired: pending },
      reconnectRequired: pending,
    };
    return structuredClone(previewAccess);
  },
  tool_mcp_status: () => ({ enabled: previewAccess.access.enabled, bridge_enabled: true, url: previewMcpUrl, token: "", snippets: [] }),
  tool_mcp_clients: () => [...previewClients.values()],
  tool_mcp_executors: () => [],
  tool_mcp_execution_grants_list: () => ({ grants: [], roots: [], derived: [] }),
  tool_mcp_client_create: ({ name, scopes }) => {
    const principal = { id: crypto.randomUUID(), name: String(name), scopes: scopes as string[] };
    previewClients.set(principal.id, principal);
    return { principal, token: `preview-${principal.id}` };
  },
  tool_mcp_client_revoke: ({ id }) => previewClients.delete(String(id)),
  tool_mcp_client_snippets: ({ token }) => [
    ["Cursor", JSON.stringify({ mcpServers: { omniget: { url: previewMcpUrl, headers: { Authorization: `Bearer ${token}` } } } }, null, 2)],
    ["Hermes Agent", `hermes mcp add omniget --url ${previewMcpUrl}`],
  ],
  tool_mcp_set_enabled: ({ enabled }) => (previewAccess.access.enabled = Boolean(enabled)),
  connect_tools: () => [
    { id: "claude-code", name: "Claude Code", installed: true, connected: false, skill: false },
    { id: "codex", name: "Codex", installed: true, connected: false, skill: false },
    { id: "cursor", name: "Cursor", installed: true, connected: false, skill: false },
  ],
  connect_tool: ({ client }) => ({ message: `Connected ${String(client ?? "agent")}` }),
  connect_ai_list: () => [],
  connect_prompt: () => "",
  connect_tunnel_status: () => ({ state: "off", url: null, error: null }),
  connect_pending: () =>
    approvalsDemo() === "dialog"
      ? [{ id: "connect-demo", client: "claude-code", client_name: "Claude Code", workspace: "/preview/project", browser: false, code: "4821", created_ms: Date.now() }]
      : [],
  llm_budget_state: () => (canvasDemo() ? demoBudget() : { policies: [], incidents: [] }),
  llm_budget_resolve: () => {
    localStorage.setItem(CANVAS_DEMO_KEY, "1");
    return { incident: { state: "resolved" }, resumed_loops: [] };
  },
  canvas_apply: ({ baseRev }) => ({ rev: Number(baseRev ?? 0) + 1 }),
  canvas_session_mark: empty,
  "plugin:path|resolve_directory": () => "/preview",
  profile_get: () => ({
    public_key_b64: "preview-public-key",
    fingerprint: "UUXLZNQXA6M5T5B3F5472XPWCF4KYRKR",
    nickname: "omniget",
    skin: { id: "default", tint: [96, 165, 250] },
  }),
  telegram_call: () => {
    throw new Error("unknown telegram command");
  },

  "plugin:app|version": () => "0.0.0-preview",
  get_install_info: () => ({
    kind: "app",
    self_update: true,
    download_url: "https://getomniget.com/download",
  }),
  "plugin:app|name": () => "OmniGet",
  "plugin:app|tauri_version": () => "2.0.0",
  get_updater_proxy_url: empty,
  log_update_check_failure: empty,
  published_release_notes: empty,
  "plugin:resources|close": empty,
  "plugin:updater|check": () => {
    const mode = localStorage.getItem("omniget.preview.update");
    if (mode === "missing-signature") throw new Error("Missing signature");
    return mode === "bad-signature" ? { rid: 1, currentVersion: "0.0.0", version: "1.0.0", body: "Preview" } : null;
  },
  "plugin:updater|download_and_install": () => {
    throw new Error("The signature verification failed");
  },
  "plugin:window|is_maximized": () => false,
  "plugin:window|is_fullscreen": () => false,
  "plugin:window|is_focused": () => true,
  "plugin:window|is_visible": () => true,
  "plugin:window|scale_factor": () => devicePixelRatio,
  "plugin:window|inner_size": () => ({ width: innerWidth, height: innerHeight }),
  "plugin:window|available_monitors": () => [],
  "plugin:dialog|open": ({ options }) => {
    const o = options as Record<string, unknown> | undefined;
    for (const dialog of [computersDialog, converterDialog, paletteDialog, fontsDialog, iconsDialog, motionDialog, boardDialog, captureDialog, studioDialog, dictationDialog, componentsDialog, phonechatDialog, pdfDialog, photosDialog, cutoutDialog]) {
      const picked = dialog(o);
      if (picked !== undefined) return picked;
    }
    return null;
  },
  "plugin:dialog|save": ({ options }) => {
    const o = options as Record<string, unknown> | undefined;
    for (const dialog of [motionSaveDialog, studioSaveDialog, phonechatSaveDialog, pdfSaveDialog]) {
      const picked = dialog(o);
      if (picked !== undefined) return picked;
    }
    return null;
  },
  "plugin:dialog|ask": () => confirm("Preview: confirm?"),
  "plugin:dialog|confirm": () => confirm("Preview: confirm?"),
  "plugin:dialog|message": (args) => {
    const msg = String(args?.message ?? "Preview: confirm?");
    const buttons = args?.buttons;
    if (buttons === "OkCancel") return confirm(msg) ? "Ok" : "Cancel";
    if (buttons === "YesNo") return confirm(msg) ? "Yes" : "No";
    if (buttons && typeof buttons === "object") {
      const rec = buttons as Record<string, unknown>;
      if (Array.isArray(rec.OkCancelCustom) && rec.OkCancelCustom.length >= 2) {
        return confirm(msg) ? String(rec.OkCancelCustom[0]) : String(rec.OkCancelCustom[1]);
      }
      if (Array.isArray(rec.YesNoCancelCustom) && rec.YesNoCancelCustom.length >= 2) {
        return confirm(msg) ? String(rec.YesNoCancelCustom[0]) : String(rec.YesNoCancelCustom[1]);
      }
      if (typeof rec.OkCustom === "string") return rec.OkCustom;
    }
    return "Ok";
  },
  "plugin:clipboard-manager|read_text": () => "",
  "plugin:clipboard-manager|write_text": ({ text }) => navigator.clipboard?.writeText(String(text ?? "")).catch(() => null) ?? null,
  "plugin:shell|open": ({ path }) => {
    window.open(String(path), "_blank", "noopener");
    return null;
  },
  ...converterFixtures,
  ...paletteFixtures,
  ...brandingFixtures,
  ...fontsFixtures,
  ...iconsFixtures,
  ...motionFixtures,
  ...boardFixtures,
  ...captureFixtures,
  ...studioFixtures,
  ...dictationFixtures,
  ...componentsFixtures,
  ...phonechatFixtures,
  ...guildchatFixtures,
  ...socialFixtures,
  ...pdfFixtures,
  ...photosFixtures,
  ...cutoutFixtures,
  ...stemsFixtures,
  ...devtoolsFixtures,
  ...proxyPoolFixtures,
  ...transferFixtures,
  ...computersFixtures,
  ...researchFixtures,
  ...quickPanelFixtures,
  phone_status: () => ({
    enabled: false,
    running: false,
    port: 47863,
    hosts: [],
    name: "Preview Mac",
    fingerprint: null,
    advertised: false,
    error: null,
    devices: 0,
    pairing: null,
  }),
  phone_devices: () => [],
  peer_host_status: () => ({
    host: {
      enabled: false,
      running: false,
      bindIp: "192.168.1.42",
      port: 47740,
      bound: null,
      interfaces: [{ ip: "192.168.1.42", kind: "lan" }],
      endpoints: [],
      devices: 0,
      pendingPairs: 0,
      tailscaleHttpsPort: 8443,
      tailscaleServeUrl: null,
      privateOnly: true,
      lastRefused: null,
      lastError: null,
      tls: { pin: "sha256/PREVIEWPIN000000000000000000000000000000000=" },
    },
    killSwitch: false,
    desktopPermissions: { os: "macos", accessibility: true, screenRecording: true, guide: [] },
    hostname: "notebook-a",
  }),
  peer_host_start: ({ bindIp }) => ({
    enabled: true,
    running: true,
    bindIp: String(bindIp ?? "192.168.1.42"),
    port: 47740,
    bound: `${String(bindIp ?? "192.168.1.42")}:47740`,
    interfaces: [{ ip: "192.168.1.42", kind: "lan" }],
    endpoints: [{ kind: "direct", url: "http://192.168.1.42:47740" }],
    devices: 0,
    pendingPairs: 0,
    tailscaleHttpsPort: 8443,
    tailscaleServeUrl: null,
    privateOnly: true,
    lastRefused: null,
    lastError: null,
    tls: { pin: "sha256/PREVIEWPIN000000000000000000000000000000000=" },
  }),
  peer_host_stop: () => ({ enabled: false, running: false, bindIp: "192.168.1.42", port: 47740, bound: null, interfaces: [{ ip: "192.168.1.42", kind: "lan" }], endpoints: [], devices: 0, pendingPairs: 0, tailscaleHttpsPort: 8443, tailscaleServeUrl: null, privateOnly: true, lastRefused: null, lastError: null, tls: null }),
  peer_host_pair_code: () => ({ code: "482910", scope: "drive", label: null, expiresAt: new Date(Date.now() + 300000).toISOString() }),
  peer_kill_switch_set: ({ on }) => Boolean(on),
  peer_discover: () => [
    { hostname: "notebook-b", os: "macos", arch: "aarch64", ip: "192.168.1.55", port: 47740, baseUrl: "https://192.168.1.55:47740", pin: "sha256/PREVIEWPEERB0000000000000000000000000000000=", version: "1.0.2" },
  ],
  peer_list: () => [],
  peer_pair: ({ url, name }) => ({
    id: "preview-peer-1",
    name: String(name ?? "notebook-b"),
    baseUrl: String(url ?? "https://192.168.1.55:47740"),
    pin: "sha256/PREVIEWPEERB0000000000000000000000000000000=",
    scope: "drive",
    hostname: "notebook-b",
    os: "macos",
    arch: "aarch64",
    pairedAt: new Date().toISOString(),
    lastSeenMs: Date.now(),
  }),
  peer_ping: () => ({ ok: true, rttMs: 2, hostname: "notebook-b", os: "macos", arch: "aarch64", killSwitch: false }),
  peer_remove: () => true,
  peer_desktop_permissions: () => ({ os: "macos", accessibility: true, screenRecording: true, guide: [] }),
  ...galleryFixtures,
};
