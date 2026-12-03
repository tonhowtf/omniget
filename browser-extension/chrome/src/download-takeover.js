export const TAKEOVER_STORAGE_KEY = "omniget_download_takeover";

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
  bypassModifier: "alt",
  skipDomains: [],
  skipExtensions: [...DEFAULT_SKIP_EXTENSIONS],
});

let cachedConfig = { ...DEFAULT_TAKEOVER_CONFIG };
let bypassUntilMs = 0;

export function markBypassActive(durationMs = 4000, now = Date.now()) {
  bypassUntilMs = Math.max(bypassUntilMs, now + durationMs);
}

export function isBypassActive(now = Date.now()) {
  return now < bypassUntilMs;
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

export function shouldInterceptDownload(item, config = cachedConfig, { now = Date.now(), bypass = isBypassActive(now) } = {}) {
  if (!config?.enabled) return { intercept: false, reason: "disabled" };
  if (bypass) return { intercept: false, reason: "bypass-shortcut" };
  if (!item || typeof item !== "object") return { intercept: false, reason: "invalid-item" };

  const url = item.finalUrl || item.url || "";
  if (!/^https?:\/\//i.test(url)) {
    return { intercept: false, reason: "non-http" };
  }
  if (item.byExtensionId) {
    return { intercept: false, reason: "by-extension" };
  }

  const host = hostOf(url);
  if (host === "127.0.0.1" || host === "localhost" || host === "[::1]") {
    return { intercept: false, reason: "loopback" };
  }
  if (host && config.skipDomains.some((d) => host === d || host.endsWith(`.${d}`))) {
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

  return { intercept: true, url, filename: item.filename || "", size: size > 0 ? size : null };
}
