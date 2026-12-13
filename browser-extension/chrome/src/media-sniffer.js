const PLATFORM_CDN_HOSTS = [
  "cdninstagram.com",
  "fbcdn.net",
  "instagram.fna.fbcdn.net",
  "tiktokcdn.com",
  "musical.ly",
  "tiktokcdn-us.com",
];

const BLOCKED_PATH_PATTERNS = [
  /\/analytics(\/|\?|$)/i,
  /\/pixel(\/|\?|\.|$)/i,
  /\/collect(\/|\?|$)/i,
  /\/beacon(\/|\?|$)/i,
  /\/telemetry(\/|\?|$)/i,
  /\/track(\/|\?|$|er)/i,
  /1x1\.gif$/i,
  /\/spacer\.gif$/i,
  /\/transparent\.gif$/i,
];

import { formatBytes } from "./format-size.js";
import { isDashManifest, isHlsManifest } from "./sniffer-filters.js";
import { isSnifferEnabled, loadSnifferState } from "./sniffer-toggle.js";
import { applyRegexRules, evaluateCapture } from "./capture-rules.js";
import { getCaptureRules, getCompiledRegexRules } from "./capture-store.js";
import {
  classifyStoredPages,
  normalizePageKey,
  storageKeyForPage,
} from "./sniffer-storage.js";
import {
  DEFAULT_BLOCKED_HOSTS,
  USER_BLOCKED_HOSTS_KEY,
  mergeBlocklists,
  isUrlHostBlocked,
} from "./blocked-hosts.js";
import { isStoreExcludedUrl } from "./store-policy.js";
import { recordRequestHeaders } from "./header-cache.js";

let activeBlocklist = mergeBlocklists(DEFAULT_BLOCKED_HOSTS, []);

async function loadUserBlocklist() {
  try {
    const data = await chrome.storage.local.get(USER_BLOCKED_HOSTS_KEY);
    const user = data?.[USER_BLOCKED_HOSTS_KEY];
    activeBlocklist = mergeBlocklists(DEFAULT_BLOCKED_HOSTS, user);
  } catch {
    activeBlocklist = mergeBlocklists(DEFAULT_BLOCKED_HOSTS, []);
  }
}

export function getActiveBlocklist() {
  return activeBlocklist.slice();
}

export async function refreshUserBlocklist() {
  await loadUserBlocklist();
  return getActiveBlocklist();
}

if (typeof chrome !== "undefined" && chrome?.storage?.local) {
  loadUserBlocklist();
  if (chrome.storage.onChanged && typeof chrome.storage.onChanged.addListener === "function") {
    chrome.storage.onChanged.addListener((changes, areaName) => {
      if (areaName !== "local") return;
      if (!(USER_BLOCKED_HOSTS_KEY in changes)) return;
      loadUserBlocklist();
    });
  }
}

const detectedMedia = new Map();
const detectedSubtitles = new Map();
const pendingRequests = new Map();
const tabPageKeys = new Map();

export const MAX_PENDING_REQUESTS = 4096;
const MAX_SUBTITLES_PER_PAGE = 50;

const SUBTITLE_EXTENSIONS = [".vtt", ".srt", ".ttml", ".dfxp", ".ass", ".ssa", ".sbv"];
const SUBTITLE_CONTENT_TYPES = [
  "text/vtt",
  "application/x-subrip",
  "application/ttml+xml",
  "text/srt",
  "application/x-ttml",
];

export function isSubtitleResource(url, contentType = "") {
  const ct = String(contentType || "").toLowerCase();
  if (ct && SUBTITLE_CONTENT_TYPES.some((t) => ct.includes(t))) {
    return true;
  }
  if (typeof url !== "string" || !url) return false;
  try {
    const path = new URL(url).pathname.toLowerCase();
    return SUBTITLE_EXTENSIONS.some((ext) => path.endsWith(ext) || path.includes(`${ext}/`));
  } catch {
    return false;
  }
}

export function inferSubtitleMeta(url, contentType = "") {
  let format = "vtt";
  let lang = "";
  let label = "";
  const ct = String(contentType || "").toLowerCase();
  if (ct.includes("subrip") || ct.includes("text/srt")) format = "srt";
  else if (ct.includes("ttml")) format = "ttml";

  try {
    const parsed = new URL(url);
    const path = parsed.pathname;
    const lowerPath = path.toLowerCase();
    for (const ext of SUBTITLE_EXTENSIONS) {
      if (lowerPath.endsWith(ext)) {
        format = ext.slice(1);
        break;
      }
    }
    for (const key of ["lang", "language", "locale", "tlang", "hl", "srclang"]) {
      const val = parsed.searchParams.get(key);
      if (val && /^[a-z]{2,3}(?:[-_][a-z0-9]{2,4})?$/i.test(val.trim())) {
        lang = val.trim();
        break;
      }
    }
    const base = decodeURIComponent(path.split("/").pop() || "").replace(/\.[a-z0-9]+$/i, "");
    if (!lang) {
      const m = base.match(/(?:^|[._-])([a-z]{2}(?:-[A-Z]{2}|_[A-Z]{2})?)(?:$|[._-])/);
      if (m) lang = m[1].replace("_", "-");
    }
    label = base || lang || format.toUpperCase();
  } catch {}

  return { format, lang, label };
}

export function trimPendingRequests(pending, max = MAX_PENDING_REQUESTS) {
  if (pending.size <= max) return 0;
  const dropCount = Math.floor(pending.size / 2);
  let dropped = 0;
  for (const key of pending.keys()) {
    if (dropped >= dropCount) break;
    pending.delete(key);
    dropped++;
  }
  return dropped;
}

export function getDetectedMedia(tabId) {
  const pageKey = tabPageKeys.get(tabId);
  if (!pageKey) return new Map();
  return detectedMedia.get(pageKey) || new Map();
}

export function getDetectedMediaForUrl(url) {
  const pageKey = normalizePageKey(url);
  if (!pageKey) return new Map();
  return detectedMedia.get(pageKey) || new Map();
}

export function getDetectedSubtitles(tabId) {
  const pageKey = tabPageKeys.get(tabId);
  if (!pageKey) return [];
  const map = detectedSubtitles.get(pageKey);
  return map ? Array.from(map.values()) : [];
}

export function getDetectedSubtitlesForUrl(url) {
  const pageKey = normalizePageKey(url);
  if (!pageKey) return [];
  const map = detectedSubtitles.get(pageKey);
  return map ? Array.from(map.values()) : [];
}

export async function recordDetectedSubtitle(tabId, entry) {
  if (!entry?.url) return false;
  const pageKey = await resolveTabPageKey(tabId);
  if (!pageKey) return false;
  let map = detectedSubtitles.get(pageKey);
  if (!map) {
    map = new Map();
    detectedSubtitles.set(pageKey, map);
  }
  if (!map.has(entry.url) && map.size >= MAX_SUBTITLES_PER_PAGE) {
    const oldest = map.keys().next().value;
    if (oldest !== undefined) map.delete(oldest);
  }
  map.set(entry.url, entry);
  return true;
}

export function clearTabMedia(tabId) {
  const pageKey = tabPageKeys.get(tabId);
  if (!pageKey) return;
  detectedMedia.delete(pageKey);
  detectedSubtitles.delete(pageKey);
  chrome.storage.local.remove(storageKeyForPage(pageKey)).catch(() => {});
}

export function getMediaCount(tabId) {
  const pageKey = tabPageKeys.get(tabId);
  if (!pageKey) return 0;
  const media = detectedMedia.get(pageKey);
  return media ? media.size : 0;
}

export function getPageKeyForTab(tabId) {
  return tabPageKeys.get(tabId) || null;
}

export function getMediaCountForPage(pageKey) {
  if (!pageKey) return 0;
  const media = detectedMedia.get(pageKey);
  return media ? media.size : 0;
}

function isBlockedHost(url) {
  return isStoreExcludedUrl(url) || isUrlHostBlocked(url, activeBlocklist);
}

function isBlockedPath(url) {
  try {
    const u = new URL(url);
    const target = u.pathname + u.search;
    return BLOCKED_PATH_PATTERNS.some(rx => rx.test(target));
  } catch { return false; }
}

export function parseContentRangeTotal(headers) {
  const header = headers?.find(h => h.name.toLowerCase() === "content-range");
  if (!header || typeof header.value !== "string") return 0;
  const match = header.value.match(/\/\s*(\d+)\s*$/);
  if (!match) return 0;
  const total = parseInt(match[1], 10);
  return Number.isFinite(total) && total > 0 ? total : 0;
}

export function getResponseTotalSize(headers) {
  const rangeTotal = parseContentRangeTotal(headers);
  if (rangeTotal > 0) return rangeTotal;
  const header = headers?.find(h => h.name.toLowerCase() === "content-length");
  const len = header ? parseInt(header.value, 10) : 0;
  return Number.isFinite(len) && len > 0 ? len : 0;
}

export function responseSupportsRange(headers) {
  if (!Array.isArray(headers)) return false;
  return headers.some((h) => {
    const name = h?.name?.toLowerCase();
    if (name === "content-range") return true;
    if (name === "accept-ranges") {
      return typeof h.value === "string" && h.value.toLowerCase().includes("bytes");
    }
    return false;
  });
}

function getContentType(headers) {
  const header = headers?.find(h => h.name.toLowerCase() === "content-type");
  return header?.value || "";
}

function getMediaType(contentType, url) {
  const ct = contentType.toLowerCase();
  if (isHlsManifest(url, contentType)) return "hls";
  if (isDashManifest(url, contentType)) return "dash";
  if (ct.includes("video/")) return "video";
  if (ct.includes("audio/")) return "audio";
  return "media";
}

function isHlsSegment(url, contentType) {
  const ct = contentType.toLowerCase();
  if (ct.includes("mp2t") || ct.includes("mpeg2-ts") || ct.includes("mpeg-ts") || ct.includes("video/mp2t")) {
    return true;
  }
  try {
    const path = new URL(url).pathname.toLowerCase();
    if (path.match(/\/seg-\d+/)) return true;
    if (path.match(/\/segment\d+/)) return true;
    if (path.match(/\/chunk-/)) return true;
    if (path.match(/\/media_\d+/)) return true;
    if (path.endsWith(".ts") && !path.endsWith(".m3u8.ts")) {
      const parts = path.split("/");
      const filename = parts[parts.length - 1];
      if (/^\d+\.ts$/.test(filename) || /^seg[-_]\d+\.ts$/.test(filename)) return true;
      if (/video\d+\.ts/.test(filename)) return true;
    }
  } catch {}
  return false;
}

function isPlatformCdnFragment(url, contentType, contentLength) {
  try {
    const host = new URL(url).hostname;
    const isPlatformCdn = PLATFORM_CDN_HOSTS.some(cdn => host.includes(cdn));
    if (!isPlatformCdn) return false;
    if (contentLength > 0 && contentLength < 5 * 1024 * 1024) return true;
    const ct = contentType.toLowerCase();
    if (ct.includes("octet-stream")) return true;
    return false;
  } catch { return false; }
}

function persistPage(pageKey) {
  const media = detectedMedia.get(pageKey);
  if (!media || media.size === 0) return;
  const arr = Array.from(media.entries());
  const payload = { media: arr, savedAt: Date.now() };
  chrome.storage.local.set({ [storageKeyForPage(pageKey)]: payload }).catch(() => {});
}

async function resolveTabPageKey(tabId) {
  if (tabPageKeys.has(tabId)) return tabPageKeys.get(tabId);
  try {
    const tab = await chrome.tabs.get(tabId);
    const pageKey = normalizePageKey(tab?.url);
    if (pageKey) tabPageKeys.set(tabId, pageKey);
    return pageKey;
  } catch {
    return null;
  }
}

export function mergeStoredMedia(target, pageKey, storedEntries) {
  let existing = target.get(pageKey);
  if (!existing) {
    existing = new Map();
    target.set(pageKey, existing);
  }
  let added = 0;
  for (const [url, entry] of storedEntries) {
    if (existing.has(url)) continue;
    existing.set(url, entry);
    added++;
  }
  return added;
}

export async function restoreMedia() {
  try {
    const data = await chrome.storage.local.get(null);
    const { valid, stale } = classifyStoredPages(data, Date.now());
    for (const entry of valid) {
      try {
        mergeStoredMedia(detectedMedia, entry.pageKey, entry.media);
      } catch {
        stale.push(entry.storageKey);
      }
    }
    if (stale.length > 0) {
      await chrome.storage.local.remove(stale).catch(() => {});
    }
  } catch {}
}

export async function recordDetectedMedia(tabId, entry) {
  if (!entry?.url) return false;
  const pageKey = await resolveTabPageKey(tabId);
  if (!pageKey) return false;
  if (!detectedMedia.has(pageKey)) {
    detectedMedia.set(pageKey, new Map());
  }
  detectedMedia.get(pageKey).set(entry.url, entry);
  persistPage(pageKey);
  return true;
}

async function resolveDetachedTabId(initiatorUrl) {
  if (!initiatorUrl || !chrome.tabs?.query) return -1;
  try {
    const origin = new URL(initiatorUrl).origin;
    const tabs = await chrome.tabs.query({});
    for (const tab of tabs) {
      if (!tab?.url || typeof tab.id !== "number") continue;
      try {
        if (new URL(tab.url).origin === origin) return tab.id;
      } catch {}
    }
  } catch {}
  return -1;
}

export function registerSnifferListeners(onMediaDetected) {
  const sendHeadersOpts = ["requestHeaders", "extraHeaders"];
  const sendHeadersListener = (details) => {
    if (details.requestHeaders?.length) {
      recordRequestHeaders(details.url, details.requestHeaders);
    }
    if (!isSnifferEnabled()) return;
    if (details.method !== "GET") {
      try {
        const host = new URL(details.url).hostname;
        if (!host.includes("googlevideo")) return;
      } catch { return; }
    }

    pendingRequests.set(details.requestId, {
      requestHeaders: details.requestHeaders || [],
      tabId: details.tabId,
      initiator: details.initiator || details.documentUrl || "",
    });
    trimPendingRequests(pendingRequests);
  };
  try {
    chrome.webRequest.onSendHeaders.addListener(
      sendHeadersListener,
      { urls: ["http://*/*", "https://*/*"] },
      sendHeadersOpts
    );
  } catch {
    chrome.webRequest.onSendHeaders.addListener(
      sendHeadersListener,
      { urls: ["http://*/*", "https://*/*"] },
      ["requestHeaders"]
    );
  }

  const headersReceivedListener = (details) => {
    const reqData = pendingRequests.get(details.requestId);
    if (reqData?.requestHeaders?.length || details.responseHeaders?.length) {
      recordRequestHeaders(details.url, reqData?.requestHeaders || [], details.responseHeaders || []);
    }
    if (!isSnifferEnabled()) {
      pendingRequests.delete(details.requestId);
      return;
    }
    if (details.statusCode < 200 || details.statusCode >= 300) {
      pendingRequests.delete(details.requestId);
      return;
    }

    const url = details.url;
    if (isBlockedHost(url) || isBlockedPath(url)) {
      pendingRequests.delete(details.requestId);
      return;
    }

    const contentType = getContentType(details.responseHeaders);
    const contentLength = getResponseTotalSize(details.responseHeaders);
    const supportsRange = responseSupportsRange(details.responseHeaders);

    if (isSubtitleResource(url, contentType)) {
      pendingRequests.delete(details.requestId);
      const meta = inferSubtitleMeta(url, contentType);
      const referer =
        reqData?.requestHeaders?.find((h) => h?.name?.toLowerCase() === "referer")?.value ||
        details.initiator ||
        details.documentUrl ||
        "";
      const origin =
        reqData?.requestHeaders?.find((h) => h?.name?.toLowerCase() === "origin")?.value ||
        "";
      const recordSubForTab = (resolvedTabId) => {
        if (resolvedTabId < 0) return;
        const entry = {
          url,
          format: meta.format,
          lang: meta.lang,
          label: meta.label,
          contentType,
          referer,
          origin,
          mediaType: "subtitle",
          detectedAt: Date.now(),
          tabId: resolvedTabId,
        };
        loadSnifferState().then((allowed) => {
          if (!allowed) return null;
          return recordDetectedSubtitle(resolvedTabId, entry).then((recorded) => {
            if (recorded) onMediaDetected(resolvedTabId, entry);
          });
        }).catch(() => {});
      };
      if (details.tabId >= 0) {
        recordSubForTab(details.tabId);
      } else {
        const originHint = details.initiator || details.documentUrl || reqData?.initiator || "";
        resolveDetachedTabId(originHint).then(recordSubForTab).catch(() => {});
      }
      return;
    }

    const regexResult = applyRegexRules(url, getCompiledRegexRules());
    if (regexResult?.action === "block") {
      pendingRequests.delete(details.requestId);
      return;
    }

    const captureUrl = regexResult?.action === "accept" ? regexResult.url : url;

    if (!regexResult) {
      if (isPlatformCdnFragment(url, contentType, contentLength)) {
        pendingRequests.delete(details.requestId);
        return;
      }

      const tables = getCaptureRules();
      const verdict = evaluateCapture({
        url,
        contentType,
        contentLength,
        extensions: tables.extensions,
        contentTypes: tables.contentTypes,
      });
      if (!verdict.capture) {
        pendingRequests.delete(details.requestId);
        return;
      }

      if (isHlsSegment(url, contentType)) {
        pendingRequests.delete(details.requestId);
        return;
      }
    }

    pendingRequests.delete(details.requestId);

    const mediaType = getMediaType(contentType, captureUrl);

    const recordForTab = (resolvedTabId) => {
      if (resolvedTabId < 0) return;
      const entry = {
        url: captureUrl,
        contentType,
        contentLength,
        supportsRange,
        mediaType,
        sizeText: formatBytes(contentLength),
        detectedAt: Date.now(),
        tabId: resolvedTabId,
        requestHeaders: reqData?.requestHeaders || [],
        responseHeaders: details.responseHeaders || [],
      };
      loadSnifferState().then((allowed) => {
        if (!allowed) return null;
        return recordDetectedMedia(resolvedTabId, entry).then((recorded) => {
          if (recorded) onMediaDetected(resolvedTabId, entry);
        });
      }).catch(() => {});
    };

    if (details.tabId >= 0) {
      recordForTab(details.tabId);
    } else {
      const originHint = details.initiator || details.documentUrl || reqData?.initiator || "";
      resolveDetachedTabId(originHint).then(recordForTab).catch(() => {});
    }
  };

  try {
    chrome.webRequest.onHeadersReceived.addListener(
      headersReceivedListener,
      { urls: ["http://*/*", "https://*/*"] },
      ["responseHeaders", "extraHeaders"]
    );
  } catch {
    chrome.webRequest.onHeadersReceived.addListener(
      headersReceivedListener,
      { urls: ["http://*/*", "https://*/*"] },
      ["responseHeaders"]
    );
  }

  chrome.webRequest.onErrorOccurred.addListener(
    (details) => { pendingRequests.delete(details.requestId); },
    { urls: ["http://*/*", "https://*/*"] }
  );

  chrome.tabs.onRemoved.addListener((tabId) => {
    tabPageKeys.delete(tabId);
  });

  chrome.tabs.onUpdated.addListener((tabId, changeInfo, tab) => {
    if (changeInfo.url) {
      const pageKey = normalizePageKey(changeInfo.url);
      if (pageKey) {
        tabPageKeys.set(tabId, pageKey);
      } else {
        tabPageKeys.delete(tabId);
      }
    } else if (tab?.url && !tabPageKeys.has(tabId)) {
      const pageKey = normalizePageKey(tab.url);
      if (pageKey) tabPageKeys.set(tabId, pageKey);
    }
  });
}
