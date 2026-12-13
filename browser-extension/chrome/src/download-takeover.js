import { hasWildcardHostPermission } from "./sniffer-toggle.js";

export const TAKEOVER_STORAGE_KEY = "omniget_download_takeover";
export const PAUSED_SITES_SESSION_KEY = "omniget_paused_sites";
export const LAST_DECLINED_SESSION_KEY = "omniget_last_declined_download";

const LINK_GUARD_SCRIPT_ID = "omniget-page-link-guard";
const LINK_GUARD_SCRIPT_FILE = "src/page-link-guard.js";
const DEFAULT_URL_BYPASS_TTL_MS = 8000;
const MAX_BYPASS_URLS = 64;

export const DEFAULT_SKIP_EXTENSIONS = Object.freeze([
  "crx",
  "xpi",
  "htm",
  "html",
  "mhtml",
  "svg",
  "json",
  "xml",
  "txt",
]);

export const DEFAULT_TAKEOVER_CONFIG = Object.freeze({
  enabled: false,
  minSizeKb: 1024,
  interceptUnknownSize: false,
  interceptMagnet: false,
  bypassModifier: "alt",
  skipDomains: [],
  skipExtensions: [...DEFAULT_SKIP_EXTENSIONS],
});

export const ACTIONABLE_DECLINE_REASONS = Object.freeze(new Set([
  "below-min-size",
  "site-paused",
  "skip-domain",
  "skip-extension",
  "unknown-size",
  "bypass-shortcut",
  "service-worker-url",
  "bridge-declined",
  "bridge-offline",
]));

let cachedConfig = { ...DEFAULT_TAKEOVER_CONFIG };
let cachedPausedSites = new Set();
let bypassUntilMs = 0;
const bypassedUrls = new Map();

function normalizeBypassUrl(rawUrl) {
  if (typeof rawUrl !== "string" || !rawUrl.trim()) return "";
  try {
    const u = new URL(rawUrl);
    u.hash = "";
    return u.href;
  } catch {
    return rawUrl.trim().split("#")[0];
  }
}

function pruneBypassedUrls(now) {
  for (const [key, exp] of bypassedUrls.entries()) {
    if (now >= exp) bypassedUrls.delete(key);
  }
  while (bypassedUrls.size > MAX_BYPASS_URLS) {
    const oldest = bypassedUrls.keys().next().value;
    if (oldest === undefined) break;
    bypassedUrls.delete(oldest);
  }
}

export function markBypassActive(durationMs = 4000, now = Date.now()) {
  bypassUntilMs = Math.max(bypassUntilMs, now + durationMs);
}

export function isBypassActive(now = Date.now()) {
  return now < bypassUntilMs;
}

export function markBypassUrl(url, durationMs = DEFAULT_URL_BYPASS_TTL_MS, now = Date.now()) {
  const key = normalizeBypassUrl(url);
  if (!key) return false;
  bypassedUrls.set(key, Math.max(bypassedUrls.get(key) || 0, now + durationMs));
  pruneBypassedUrls(now);
  return true;
}

export function isUrlBypassed(url, now = Date.now()) {
  const key = normalizeBypassUrl(url);
  if (!key) return false;
  pruneBypassedUrls(now);
  const exp = bypassedUrls.get(key);
  return typeof exp === "number" && now < exp;
}

export function clearBypassUrls() {
  bypassedUrls.clear();
  bypassUntilMs = 0;
}

export function normalizeSiteHost(rawUrlOrHost) {
  if (!rawUrlOrHost || typeof rawUrlOrHost !== "string") return "";
  try {
    const h = rawUrlOrHost.includes("://") ? new URL(rawUrlOrHost).hostname : rawUrlOrHost;
    return h.toLowerCase().replace(/^www\./, "");
  } catch {
    return rawUrlOrHost.trim().toLowerCase().replace(/^www\./, "");
  }
}

export async function loadPausedSites({ session = globalThis.chrome?.storage?.session } = {}) {
  try {
    const data = await session?.get?.(PAUSED_SITES_SESSION_KEY);
    const arr = Array.isArray(data?.[PAUSED_SITES_SESSION_KEY]) ? data[PAUSED_SITES_SESSION_KEY] : [];
    cachedPausedSites = new Set(arr.map(normalizeSiteHost).filter(Boolean));
  } catch {
    cachedPausedSites = new Set();
  }
  return cachedPausedSites;
}

export function getPausedSites() {
  return new Set(cachedPausedSites);
}

export function isSitePaused(urlOrHost, pausedSet = cachedPausedSites) {
  const host = normalizeSiteHost(urlOrHost);
  if (!host || !pausedSet || pausedSet.size === 0) return false;
  for (const entry of pausedSet) {
    if (host === entry || host.endsWith(`.${entry}`)) return true;
  }
  return false;
}

export async function setSitePaused(
  urlOrHost,
  paused,
  { session = globalThis.chrome?.storage?.session } = {}
) {
  const host = normalizeSiteHost(urlOrHost);
  if (!host) return false;
  if (paused) cachedPausedSites.add(host);
  else cachedPausedSites.delete(host);
  try {
    await session?.set?.({ [PAUSED_SITES_SESSION_KEY]: [...cachedPausedSites] });
  } catch {}
  return cachedPausedSites.has(host);
}

export function formatMinSizeLabel(minSizeKb) {
  const kb = Number(minSizeKb) || 0;
  if (kb >= 1024 && kb % 1024 === 0) return `${kb / 1024} MB`;
  if (kb >= 1024) return `${(kb / 1024).toFixed(1)} MB`;
  return `${kb} KB`;
}

export function explainDeclinedReason(reason, config = cachedConfig) {
  switch (reason) {
    case "below-min-size":
      return `below ${formatMinSizeLabel(config?.minSizeKb ?? 1024)} limit`;
    case "site-paused":
      return "paused on this site";
    case "skip-domain":
      return "domain is on skip list";
    case "skip-extension":
      return "file type is skipped";
    case "unknown-size":
      return "file size unknown";
    case "bypass-shortcut":
      return "bypassed with modifier key";
    case "service-worker-url":
      return "browser-only stream";
    case "bridge-offline":
      return "OmniGet was not running";
    case "bridge-declined":
      return "OmniGet left this to the browser";
    default:
      return reason || "kept in browser";
  }
}

export async function recordLastDeclined(
  { name = "", why = "", reason = "", host = "", url = "", at = Date.now() } = {},
  { session = globalThis.chrome?.storage?.session } = {}
) {
  if (!ACTIONABLE_DECLINE_REASONS.has(reason)) return null;
  const entry = {
    name: String(name || "").slice(0, 120),
    why: why || explainDeclinedReason(reason),
    reason,
    host: normalizeSiteHost(host || url),
    url: String(url || "").slice(0, 512),
    at,
  };
  try {
    await session?.set?.({ [LAST_DECLINED_SESSION_KEY]: entry });
  } catch {}
  return entry;
}

export async function getLastDeclined({ session = globalThis.chrome?.storage?.session } = {}) {
  try {
    const data = await session?.get?.(LAST_DECLINED_SESSION_KEY);
    return data?.[LAST_DECLINED_SESSION_KEY] || null;
  } catch {
    return null;
  }
}

export async function clearLastDeclined({ session = globalThis.chrome?.storage?.session } = {}) {
  try {
    await session?.remove?.(LAST_DECLINED_SESSION_KEY);
  } catch {
    try {
      await session?.set?.({ [LAST_DECLINED_SESSION_KEY]: null });
    } catch {}
  }
}

export function isServiceWorkerOrEphemeralUrl(rawUrl) {
  if (typeof rawUrl !== "string" || !rawUrl) return false;
  let parsed;
  try {
    parsed = new URL(rawUrl);
  } catch {
    return false;
  }
  const host = parsed.hostname.toLowerCase();
  const path = parsed.pathname.toLowerCase();

  // WHY: Telegram Web streams decrypted chunks through an in-browser service worker.
  if (host === "web.telegram.org" || host.endsWith(".web.telegram.org")) {
    if (
      path.includes("/k/d/") ||
      path.includes("/a/progressive/") ||
      path.includes("/k/stream/") ||
      path.includes("/a/download/")
    ) {
      return true;
    }
  }

  // WHY: Google Colab runtime proxies authenticate to ephemeral browser-bound tunnels.
  if (host.endsWith(".prod.r.colab.dev")) {
    return true;
  }
  if (
    host === "colab.googleusercontent.com" &&
    (parsed.searchParams.has("colab-runtime-proxy-token") ||
      path.includes("/files/") ||
      path.includes("/api/contents/"))
  ) {
    return true;
  }

  // WHY: WeTransfer E2E decryption runs inside a local service-worker bartender route.
  if (
    (host === "wetransfer.com" || host.endsWith(".wetransfer.com")) &&
    path.includes("/download/local-bartender/")
  ) {
    return true;
  }

  // WHY: Google Drive/Docs print PDFs rely on browser print pipeline tokens.
  if (host === "drive.google.com" || host === "docs.google.com") {
    if (
      path.includes("/printpdf") ||
      /\/viewerng\/[^/]*print/i.test(path) ||
      parsed.searchParams.get("print") === "true" ||
      parsed.searchParams.get("export") === "print"
    ) {
      return true;
    }
  }

  return false;
}

export function normalizeTakeoverConfig(raw) {
  const src = raw && typeof raw === "object" ? raw : {};
  const minSizeKb = Number.isFinite(Number(src.minSizeKb))
    ? Math.max(0, Math.floor(Number(src.minSizeKb)))
    : DEFAULT_TAKEOVER_CONFIG.minSizeKb;
  const bypassModifier = ["alt", "ctrl", "shift", "meta", "none"].includes(src.bypassModifier)
    ? src.bypassModifier
    : "alt";
  const skipDomains = Array.isArray(src.skipDomains)
    ? [...new Set(src.skipDomains.map((d) => String(d).trim().toLowerCase().replace(/^www\./, "")).filter(Boolean))]
    : [];
  const skipExtensions = Array.isArray(src.skipExtensions)
    ? [...new Set(src.skipExtensions.map((e) => String(e).trim().toLowerCase().replace(/^\.+/, "")).filter(Boolean))]
    : [...DEFAULT_SKIP_EXTENSIONS];
  return {
    enabled: src.enabled === true,
    minSizeKb,
    interceptUnknownSize: src.interceptUnknownSize === true,
    interceptMagnet: src.interceptMagnet === true,
    bypassModifier,
    skipDomains,
    skipExtensions,
  };
}

export async function loadTakeoverConfig({ storage = globalThis.chrome?.storage?.local } = {}) {
  try {
    const data = await storage?.get?.(TAKEOVER_STORAGE_KEY);
    cachedConfig = normalizeTakeoverConfig(data?.[TAKEOVER_STORAGE_KEY]);
  } catch {
    cachedConfig = { ...DEFAULT_TAKEOVER_CONFIG };
  }
  return cachedConfig;
}

export function getTakeoverConfig() {
  return cachedConfig;
}

export async function saveTakeoverConfig(next, { storage = globalThis.chrome?.storage?.local } = {}) {
  cachedConfig = normalizeTakeoverConfig(next);
  try {
    await storage?.set?.({ [TAKEOVER_STORAGE_KEY]: cachedConfig });
  } catch {}
  return cachedConfig;
}

export async function registerLinkGuardScript() {
  if (typeof chrome === "undefined" || !chrome.scripting?.registerContentScripts) return false;
  let matches = ["*://*/*"];
  if (!(await hasWildcardHostPermission())) {
    try {
      const granted = await chrome.permissions?.getAll?.();
      const origins = Array.isArray(granted?.origins)
        ? granted.origins.filter((o) => /^(\*|https?):\/\//.test(o) && !o.includes("127.0.0.1") && !o.includes("localhost"))
        : [];
      if (origins.length === 0) return false;
      matches = origins;
    } catch {
      return false;
    }
  }
  await unregisterLinkGuardScript();
  try {
    await chrome.scripting.registerContentScripts([
      {
        id: LINK_GUARD_SCRIPT_ID,
        js: [LINK_GUARD_SCRIPT_FILE],
        matches,
        runAt: "document_start",
        allFrames: true,
        persistAcrossSessions: true,
      },
    ]);
    return true;
  } catch {
    return false;
  }
}

export async function unregisterLinkGuardScript() {
  if (typeof chrome === "undefined" || !chrome.scripting?.unregisterContentScripts) return false;
  try {
    await chrome.scripting.unregisterContentScripts({ ids: [LINK_GUARD_SCRIPT_ID] });
  } catch {}
  return true;
}

export async function syncLinkGuardRegistration(config = cachedConfig) {
  if (config?.enabled || config?.interceptMagnet) {
    return registerLinkGuardScript();
  }
  return unregisterLinkGuardScript();
}

export async function hasDownloadsPermission() {
  try {
    if (!globalThis.chrome?.permissions?.contains) return Boolean(globalThis.chrome?.downloads);
    return await chrome.permissions.contains({ permissions: ["downloads"] });
  } catch {
    return false;
  }
}

export async function requestDownloadsPermission() {
  try {
    if (!globalThis.chrome?.permissions?.request) return Boolean(globalThis.chrome?.downloads);
    return await chrome.permissions.request({ permissions: ["downloads"] });
  } catch {
    return false;
  }
}

function extensionOf(filename, url) {
  const pick = (str) => {
    if (typeof str !== "string" || !str) return "";
    const clean = str.split(/[?#]/)[0];
    const base = clean.split(/[\\/]/).pop() || "";
    const dot = base.lastIndexOf(".");
    if (dot <= 0 || dot === base.length - 1) return "";
    return base.slice(dot + 1).toLowerCase();
  };
  return pick(filename) || pick(url);
}

function hostOf(url) {
  try {
    return new URL(url).hostname.toLowerCase().replace(/^www\./, "");
  } catch {
    return "";
  }
}

export function shouldInterceptDownload(
  item,
  config = cachedConfig,
  {
    now = Date.now(),
    bypass = undefined,
    pausedSites = cachedPausedSites,
    pageUrl = "",
    redirectHops = [],
  } = {}
) {
  if (!config?.enabled) return { intercept: false, reason: "disabled" };
  if (!item || typeof item !== "object") return { intercept: false, reason: "invalid-item" };

  const url = item.finalUrl || item.url || "";
  const urlBypassed =
    isUrlBypassed(item.url, now) ||
    isUrlBypassed(item.finalUrl, now) ||
    (Array.isArray(redirectHops) && redirectHops.some((hop) => isUrlBypassed(hop, now)));
  const globalBypassed = bypass !== undefined ? Boolean(bypass) : isBypassActive(now);
  if (urlBypassed || globalBypassed) {
    return { intercept: false, reason: "bypass-shortcut" };
  }

  if (!/^https?:\/\//i.test(url)) {
    return { intercept: false, reason: "non-http" };
  }
  if (item.byExtensionId) {
    return { intercept: false, reason: "by-extension" };
  }
  if (
    isServiceWorkerOrEphemeralUrl(url) ||
    (item.url && item.url !== url && isServiceWorkerOrEphemeralUrl(item.url))
  ) {
    return { intercept: false, reason: "service-worker-url" };
  }

  const host = hostOf(url);
  if (host === "127.0.0.1" || host === "localhost" || host === "[::1]") {
    return { intercept: false, reason: "loopback" };
  }

  if (
    isSitePaused(url, pausedSites) ||
    isSitePaused(item.url, pausedSites) ||
    isSitePaused(item.referrer, pausedSites) ||
    isSitePaused(pageUrl, pausedSites)
  ) {
    return { intercept: false, reason: "site-paused" };
  }

  const refHost = hostOf(pageUrl || item.referrer || "");
  const matchesSkipDomain = (h) => h && config.skipDomains.some((d) => h === d || h.endsWith(`.${d}`));
  if (matchesSkipDomain(host) || matchesSkipDomain(refHost)) {
    return { intercept: false, reason: "skip-domain" };
  }

  const ext = extensionOf(item.filename, url);
  if (ext && config.skipExtensions.includes(ext)) {
    return { intercept: false, reason: "skip-extension" };
  }

  const size = typeof item.fileSize === "number" && item.fileSize > 0
    ? item.fileSize
    : (typeof item.totalBytes === "number" && item.totalBytes > 0 ? item.totalBytes : -1);

  if (size < 0) {
    if (!config.interceptUnknownSize) {
      return { intercept: false, reason: "unknown-size" };
    }
  } else {
    const minBytes = config.minSizeKb * 1024;
    if (minBytes > 0 && size < minBytes) {
      return { intercept: false, reason: "below-min-size" };
    }
  }

  return {
    intercept: true,
    url,
    originalUrl: item.url || url,
    filename: item.filename || "",
    mime: item.mime || "",
    size: size > 0 ? size : null,
  };
}
