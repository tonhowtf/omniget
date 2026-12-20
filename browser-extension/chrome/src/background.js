import {
  collectCookiesForTransfer,
  extractCookiesForPlatform,
  loadPlatformCookieDomains,
} from "./cookies.js";
import { detectSupportedMediaUrl, detectCoursePage } from "./detect.js";
import { createActionFeedbackController } from "./action-feedback.js";
import {
  registerSnifferListeners,
  getMediaCount,
  getMediaCountForPage,
  getDetectedMedia,
  getDetectedMediaForUrl,
  getDetectedSubtitles,
  getDetectedSubtitlesForUrl,
  getPageKeyForTab,
  recordDetectedMedia,
  restoreMedia,
} from "./media-sniffer.js";
import { summarizeCookies } from "./cookie-summary.js";
import { loadSnifferState, isSnifferEnabled, setSnifferEnabled } from "./sniffer-toggle.js";
import {
  loadDeepSearchState,
  isDeepSearchEnabled,
  isDeepSearchSupported,
  setDeepSearchEnabled,
  shouldSkipDeepSearch,
} from "./deep-search-toggle.js";
import { loadH264State, isH264Enabled, isBlock60, setH264 } from "./h264-toggle.js";
import { STORE_BUILD, isStoreExcludedPlatform, isStoreExcludedUrl } from "./store-policy.js";
import {
  registerContextMenu,
  isContextMenuId,
  isDraftMenuId,
  isSavePageMenuId,
  isCloneSiteMenuId,
  isSubtitlesMenuId,
  isShareAiMenuId,
  urlsForMenuClick,
} from "./context-menu.js";
import {
  hasDebuggerPermission,
  requestDebuggerPermission,
  cloneTabWithDebugger,
} from "./site-clone.js";
import { isSiteSignInEnabled } from "./site-signin-prefs.js";
import { openOmnigetScheme } from "./send-via-scheme.js";
import { isSyntheticManifestUrl } from "./synthetic-manifest.js";
import { resolveHeadersForUrl } from "./header-cache.js";
import { stripCredentialHeaders } from "./header-allowlist.js";
import {
  loadTakeoverConfig,
  getTakeoverConfig,
  saveTakeoverConfig,
  hasDownloadsPermission,
  requestDownloadsPermission,
  shouldInterceptDownload,
  markBypassActive,
  markBypassUrl,
  loadPausedSites,
  getPausedSites,
  isSitePaused,
  setSitePaused,
  recordLastDeclined,
  getLastDeclined,
  clearLastDeclined,
  explainDeclinedReason,
  syncLinkGuardRegistration,
} from "./download-takeover.js";
import {
  loadVideoOverlayState,
  isVideoOverlayEnabled,
  isOverlayHideInFullscreen,
  setOverlayHideInFullscreen,
  setVideoOverlayEnabled,
} from "./media-overlay-toggle.js";
import { updateActionProgressRing } from "./icon-progress.js";
import {
  loadBridgeConfig,
  getBridgeStatus,
  waitForBridgeOnline,
  sendViaBridge,
  sendCookiesViaBridge,
  fetchQueueViaBridge,
  sendQueueActionViaBridge,
  fetchExtensionRules,
  lookupVideoFormats,
  openCourseViaBridge,
  bufferOfflinePayload,
  flushOfflinePayloads,
  checkDownloadedViaBridge,
  savePageViaBridge,
  saveSiteViaBridge,
  shareToAiViaBridge,
} from "./bridge-client.js";

const LEGACY_AUTOPAIR_ALARM = "omniget-autopair";
const PROTOCOL_VERSION = 1;
const POST_BODY_MAX_BYTES = 512 * 1024;
const POST_BODY_TTL_MS = 60_000;
const REDIRECT_HOP_TTL_MS = 120_000;
const RECENT_TAB_TTL_MS = 10_000;
const TAKEOVER_BRIDGE_TIMEOUT_MS = 4000;
const COOKIE_LAST_SENT_SESSION_KEY = "omniget_cookie_last_sent_at";

function clearLegacyAutoPairAlarm() {
  try {
    Promise.resolve(chrome.alarms?.clear?.(LEGACY_AUTOPAIR_ALARM)).catch(() => {});
  } catch {}
}

function getIconPath(iconSet) {
  return {
    16: chrome.runtime.getURL(iconSet[16]),
    24: chrome.runtime.getURL(iconSet[24]),
    32: chrome.runtime.getURL(iconSet[32]),
    48: chrome.runtime.getURL(iconSet[48]),
  };
}

const ACTIVE_ICON_PATHS = Object.freeze({
  16: "icons/active-16.png",
  24: "icons/active-24.png",
  32: "icons/active-32.png",
  48: "icons/active-48.png",
});

const INACTIVE_ICON_PATHS = Object.freeze({
  16: "icons/inactive-16.png",
  24: "icons/inactive-24.png",
  32: "icons/inactive-32.png",
  48: "icons/inactive-48.png",
});

const actionFeedback = createActionFeedbackController({
  setBadgeText: (details) => chrome.action.setBadgeText(details),
  setBadgeBackgroundColor: (details) => chrome.action.setBadgeBackgroundColor(details),
});

registerSnifferListeners(onMediaDetected);

loadSnifferState().catch(() => {});
loadDeepSearchState().catch(() => {});
loadH264State().catch(() => {});
loadPausedSites().catch(() => {});
loadTakeoverConfig()
  .then((cfg) => {
    ensureTakeoverListener();
    return syncLinkGuardRegistration(cfg);
  })
  .catch(() => {});
loadVideoOverlayState().catch(() => {});
restoreMedia().catch(() => {});
flushOfflinePayloads().catch(() => {});

// Memory-only POST body & redirect hop caches (never persisted to disk).
const recentPostBodies = new Map();
const redirectHopsByReqId = new Map();
const redirectHopsByUrl = new Map();
const recentOpenedTabs = new Map();
const handledDownloadIds = new Set();

function pruneTimedMap(map, ttlMs, maxSize, now = Date.now()) {
  for (const [k, v] of map.entries()) {
    if (now - (v?.ts || 0) > ttlMs) map.delete(k);
  }
  while (map.size > maxSize) {
    const oldest = map.keys().next().value;
    if (oldest === undefined) break;
    map.delete(oldest);
  }
}

function encodeRequestBody(requestBody) {
  if (!requestBody || typeof requestBody !== "object") return null;
  if (requestBody.formData && typeof requestBody.formData === "object") {
    const params = new URLSearchParams();
    for (const [key, values] of Object.entries(requestBody.formData)) {
      if (Array.isArray(values)) {
        for (const v of values) params.append(key, String(v));
      }
    }
    const text = params.toString();
    if (!text || text.length > POST_BODY_MAX_BYTES) return null;
    return { body: text, contentType: "application/x-www-form-urlencoded" };
  }
  if (Array.isArray(requestBody.raw) && requestBody.raw.length > 0) {
    let total = 0;
    const chunks = [];
    for (const part of requestBody.raw) {
      if (!part?.bytes) continue;
      const view = new Uint8Array(part.bytes);
      total += view.byteLength;
      if (total > POST_BODY_MAX_BYTES) return null;
      chunks.push(view);
    }
    if (total === 0) return null;
    const merged = new Uint8Array(total);
    let offset = 0;
    for (const c of chunks) {
      merged.set(c, offset);
      offset += c.byteLength;
    }
    try {
      const text = new TextDecoder("utf-8", { fatal: true }).decode(merged);
      const trimmed = text.trimStart();
      const contentType =
        trimmed.startsWith("{") || trimmed.startsWith("[")
          ? "application/json"
          : "application/x-www-form-urlencoded";
      return { body: text, contentType };
    } catch {
      return null;
    }
  }
  return null;
}

function takeRecentPostBody(url) {
  if (!url) return null;
  const now = Date.now();
  pruneTimedMap(recentPostBodies, POST_BODY_TTL_MS, 64, now);
  const entry = recentPostBodies.get(url);
  if (!entry || now - entry.ts > POST_BODY_TTL_MS) return null;
  return entry;
}

function getRedirectHops(url) {
  if (!url) return [];
  const now = Date.now();
  pruneTimedMap(redirectHopsByUrl, REDIRECT_HOP_TTL_MS, 256, now);
  const entry = redirectHopsByUrl.get(url);
  if (!entry || now - entry.ts > REDIRECT_HOP_TTL_MS) return [];
  return entry.hops.slice();
}

try {
  chrome.webRequest?.onBeforeRequest?.addListener(
    (details) => {
      if (details.method !== "POST" || !details.requestBody) return;
      const encoded = encodeRequestBody(details.requestBody);
      if (!encoded) return;
      const now = Date.now();
      recentPostBodies.set(details.url, { ...encoded, ts: now });
      pruneTimedMap(recentPostBodies, POST_BODY_TTL_MS, 64, now);
    },
    { urls: ["http://*/*", "https://*/*"] },
    ["requestBody"]
  );
} catch {}

try {
  chrome.webRequest?.onBeforeRedirect?.addListener(
    (details) => {
      if (!details?.url || !details?.redirectUrl) return;
      const now = Date.now();
      const prev = redirectHopsByReqId.get(details.requestId);
      const hops = prev ? [...prev.hops] : [details.url];
      if (hops[hops.length - 1] !== details.url) hops.push(details.url);
      if (hops[hops.length - 1] !== details.redirectUrl) hops.push(details.redirectUrl);
      const record = { hops: hops.slice(-12), tabId: details.tabId, ts: now };
      redirectHopsByReqId.set(details.requestId, record);
      redirectHopsByUrl.set(details.redirectUrl, record);
      pruneTimedMap(redirectHopsByReqId, REDIRECT_HOP_TTL_MS, 256, now);
      pruneTimedMap(redirectHopsByUrl, REDIRECT_HOP_TTL_MS, 256, now);
    },
    { urls: ["http://*/*", "https://*/*"] }
  );
} catch {}

chrome.tabs?.onCreated?.addListener((tab) => {
  if (typeof tab?.id !== "number") return;
  const now = Date.now();
  recentOpenedTabs.set(tab.id, { ts: now, openerTabId: tab.openerTabId ?? null });
  pruneTimedMap(recentOpenedTabs, RECENT_TAB_TTL_MS, 32, now);
});

chrome.tabs?.onRemoved?.addListener((tabId) => {
  recentOpenedTabs.delete(tabId);
});

async function closeLeftTab(item, hops = []) {
  if (!chrome.tabs?.query || !chrome.tabs?.remove) return;
  const now = Date.now();
  pruneTimedMap(recentOpenedTabs, RECENT_TAB_TTL_MS, 32, now);
  if (recentOpenedTabs.size === 0) return;

  const matchUrls = new Set([item?.url, item?.finalUrl, ...hops].filter(Boolean));
  try {
    const tabs = await chrome.tabs.query({});
    const windowTabCounts = new Map();
    for (const t of tabs) {
      windowTabCounts.set(t.windowId, (windowTabCounts.get(t.windowId) || 0) + 1);
    }
    for (const tab of tabs) {
      const meta = recentOpenedTabs.get(tab.id);
      if (!meta || now - meta.ts > 8000) continue;
      if ((windowTabCounts.get(tab.windowId) || 0) <= 1) continue;
      const u = tab.url || "";
      const p = tab.pendingUrl || "";
      const isBlank =
        (!u || u === "about:blank") && (!p || p === "about:blank" || matchUrls.has(p));
      const isDownloadUrl = matchUrls.has(u) || matchUrls.has(p);
      if (isBlank || isDownloadUrl) {
        recentOpenedTabs.delete(tab.id);
        await chrome.tabs.remove(tab.id).catch(() => {});
        break;
      }
    }
  } catch {}
}

function filenameFromUrl(rawUrl) {
  try {
    const last = new URL(rawUrl).pathname.split("/").pop() || "";
    return decodeURIComponent(last).slice(0, 100) || rawUrl;
  } catch {
    return String(rawUrl || "").slice(0, 100);
  }
}

async function handleTakeoverDownload(item, suggest) {
  const safeSuggest = () => {
    if (typeof suggest === "function") {
      try { suggest(); } catch {}
    }
  };
  if (!item || handledDownloadIds.has(item.id)) {
    safeSuggest();
    return;
  }
  handledDownloadIds.add(item.id);
  setTimeout(() => handledDownloadIds.delete(item.id), 30_000);

  const config = getTakeoverConfig();
  if (!config?.enabled) {
    safeSuggest();
    return;
  }

  await loadPausedSites().catch(() => {});
  let pageUrl = item.referrer || "";
  let cookieStoreId = null;
  try {
    const [activeTab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
    if (!pageUrl && activeTab?.url) pageUrl = activeTab.url;
    cookieStoreId = activeTab?.cookieStoreId || null;
  } catch {}

  const primaryUrl = item.finalUrl || item.url || "";
  const hops = getRedirectHops(primaryUrl);
  const verdict = shouldInterceptDownload(item, config, {
    pausedSites: getPausedSites(),
    pageUrl,
    redirectHops: hops,
  });

  if (!verdict.intercept) {
    await recordLastDeclined({
      name: item.filename || filenameFromUrl(primaryUrl),
      reason: verdict.reason,
      why: explainDeclinedReason(verdict.reason, config),
      host: pageUrl || item.referrer || primaryUrl,
      url: primaryUrl,
    });
    safeSuggest();
    return;
  }

  const cachedHeaders =
    (await resolveHeadersForUrl(verdict.url, cookieHeaderForUrl)) ||
    (verdict.originalUrl && verdict.originalUrl !== verdict.url
      ? await resolveHeadersForUrl(verdict.originalUrl, cookieHeaderForUrl)
      : null);
  const postData =
    takeRecentPostBody(verdict.originalUrl) ||
    takeRecentPostBody(verdict.url);

  // WHY: Never cancel the browser download until OmniGet confirms ok: true within timeout.
  const res = await handleSendToApp({
    type: "sendToOmniGet",
    url: verdict.originalUrl || verdict.url,
    finalUrl: verdict.url !== verdict.originalUrl ? verdict.url : undefined,
    platform: "direct_file",
    referer: item.referrer || pageUrl || "",
    pageUrl,
    filename: verdict.filename || undefined,
    expectedMime: verdict.mime || undefined,
    expectedSize: verdict.size || undefined,
    size: verdict.size || undefined,
    headers: cachedHeaders || undefined,
    postBody: postData?.body,
    postType: postData?.contentType,
    redirectHops: hops,
    cookieStoreId,
    skipPageMeta: true,
    waitForResult: true,
    timeoutMs: TAKEOVER_BRIDGE_TIMEOUT_MS,
    noOfflineFallback: true,
  });

  if (res?.ok) {
    try { await chrome.downloads.cancel(item.id); } catch {}
    try { await chrome.downloads.erase({ id: item.id }); } catch {}
    safeSuggest();
    void closeLeftTab(item, hops);
    return;
  }

  const failReason = res?.reason === "fetch-failed" ? "bridge-offline" : "bridge-declined";
  await recordLastDeclined({
    name: verdict.filename || filenameFromUrl(verdict.url),
    reason: failReason,
    why: explainDeclinedReason(failReason, config),
    host: pageUrl || item.referrer || verdict.url,
    url: verdict.url,
  });
  safeSuggest();
}

let takeoverListenerAttached = false;
function ensureTakeoverListener() {
  if (takeoverListenerAttached) return;
  if (!chrome.downloads) return;

  if (typeof chrome.downloads.onDeterminingFilename?.addListener === "function") {
    takeoverListenerAttached = true;
    chrome.downloads.onDeterminingFilename.addListener((item, suggest) => {
      if (!getTakeoverConfig()?.enabled) return;
      void handleTakeoverDownload(item, suggest);
      return true;
    });
    return;
  }

  if (typeof chrome.downloads.onCreated?.addListener === "function") {
    takeoverListenerAttached = true;
    chrome.downloads.onCreated.addListener((item) => {
      if (!getTakeoverConfig()?.enabled) return;
      void handleTakeoverDownload(item, null);
    });
  }
}

let wakeFlushInFlight = null;
function scheduleWakeAndFlush() {
  if (wakeFlushInFlight) return wakeFlushInFlight;
  wakeFlushInFlight = (async () => {
    const online = await waitForBridgeOnline({ maxWaitMs: 10_000 });
    if (online.ok) {
      await flushOfflinePayloads().catch(() => {});
    }
    return online;
  })().finally(() => {
    wakeFlushInFlight = null;
  });
  return wakeFlushInFlight;
}

chrome.runtime.onInstalled.addListener(async (details) => {
  clearLegacyAutoPairAlarm();
  registerContextMenu();
  refreshActiveTab().catch(() => {});
  if (typeof chrome.runtime.openOptionsPage !== "function") return;
  try {
    const stored = await chrome.storage.local.get("bridge_token");
    const token = typeof stored?.bridge_token === "string" ? stored.bridge_token.trim() : "";
    if (!token) {
      chrome.runtime.openOptionsPage().catch(() => {});
    }
  } catch {
    if (details?.reason === "install") {
      chrome.runtime.openOptionsPage().catch(() => {});
    }
  }
});

async function handleSaveWebPage(tab) {
  if (!tab?.id || !tab?.url || !/^https?:\/\//i.test(tab.url)) {
    return { ok: false, message: "Active tab is not an HTTP(S) page" };
  }
  try {
    const [{ result: html } = {}] = await chrome.scripting.executeScript({
      target: { tabId: tab.id },
      func: async () => {
        const mod = await import(chrome.runtime.getURL("src/page-snapshot.js"));
        return mod.captureSingleFileHtml(document, window);
      },
    });
    if (!html) return { ok: false, message: "Could not capture page HTML" };
    const saved = await savePageViaBridge({
      url: tab.url,
      title: tab.title || "",
      html,
    });
    if (saved?.ok) {
      actionFeedback.showSuccessBadge(tab.id);
      return saved;
    }
    return saved || { ok: false, message: "Bridge rejected page snapshot" };
  } catch (error) {
    return { ok: false, message: error?.message ?? String(error) };
  }
}

async function handleCloneSite(tab) {
  if (!tab?.id || !tab?.url || !/^https?:\/\//i.test(tab.url)) {
    return { ok: false, message: "Active tab is not an HTTP(S) page" };
  }
  let granted = await hasDebuggerPermission();
  if (!granted) {
    granted = await requestDebuggerPermission();
  }
  if (!granted) {
    return { ok: false, reason: "permission_denied", message: "Debugger permission is required to clone a site offline." };
  }
  try {
    const resources = await cloneTabWithDebugger(tab.id, tab.url);
    if (!resources.length) {
      return { ok: false, message: "No network resources were captured." };
    }
    const saved = await saveSiteViaBridge({
      url: tab.url,
      title: tab.title || "",
      resources,
    });
    if (saved?.ok) {
      actionFeedback.showSuccessBadge(tab.id);
    }
    return saved;
  } catch (error) {
    return { ok: false, message: error?.message ?? String(error) };
  }
}

async function handleShareVideoToAi(url, tab) {
  if (!url) return { ok: false, message: "Missing URL" };
  const existing = await checkDownloadedViaBridge(url).catch(() => null);
  if (existing?.downloaded && existing?.item?.id) {
    return shareToAiViaBridge({ item_id: existing.item.id, copy: true });
  }
  const detected = detectSupportedMediaUrl(url);
  return handleSendToApp({
    type: "sendToOmniGet",
    url,
    platform: detected?.supported ? detected.platform : "generic",
    referer: tab?.url || "",
    title: tab?.title || "",
    shareToAi: true,
  });
}

async function handleOpenCourseInOmniGet(msg, senderTab) {
  const url = msg.url || senderTab?.url || "";
  if (!url || !/^https?:\/\//i.test(url)) {
    return { ok: false, reason: "invalid-url", message: "Invalid course URL" };
  }
  const course = detectCoursePage(url);
  const domains = Array.isArray(msg.domains) && msg.domains.length > 0
    ? msg.domains
    : (course?.domains || []);
  const storeId = msg.cookieStoreId || senderTab?.cookieStoreId || null;
  const cachedHeaders = await resolveHeadersForUrl(url, cookieHeaderForUrl).catch(() => null);
  const sentCookieHeader = cachedHeaders?.Cookie || cachedHeaders?.cookie || "";

  let cookies = [];
  const allowSignIn = await isSiteSignInEnabled(url).catch(() => true);
  if (allowSignIn) {
    cookies = await collectCookiesForTransfer({
      urls: [url],
      domains,
      topLevelUrl: url,
      storeId,
      sentCookieHeader,
      sentCookieUrl: url,
    }).catch(() => []);
  }

  const title = msg.title || senderTab?.title || course?.name || "";
  if (cookies.length > 0) {
    await sendCookiesViaBridge(cookies, {
      sourceUrl: url,
      pageTitle: title || null,
      alias: course ? `${course.name} (${course.host})` : null,
    }).catch(() => {});
  }

  const payload = {
    url,
    pageUrl: url,
    title,
    openApp: true,
  };
  if (cookies.length > 0) payload.cookies = cookies;

  const res = await openCourseViaBridge(payload);
  if (res?.ok) {
    return {
      ok: true,
      viaBridge: true,
      cookieCount: cookies.length,
      action: res.action || "course",
    };
  }

  if (res?.reason === "fetch-failed") {
    const cfg = await loadBridgeConfig();
    if (cfg.token) {
      await bufferOfflinePayload({ type: "enqueue", ...payload, action: "course", protocolVersion: PROTOCOL_VERSION });
      const wake = await openOmnigetScheme("omniget://wake");
      void scheduleWakeAndFlush();
      return {
        ok: Boolean(wake?.ok),
        viaWake: true,
        buffered: true,
        cookieCount: cookies.length,
        reason: wake?.ok ? null : wake?.reason,
      };
    }
  }

  return {
    ok: false,
    reason: res?.reason || "bridge-failed",
    message: res?.message || "Could not open course in OmniGet",
  };
}

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (!isContextMenuId(info.menuItemId)) return;

  if (isSavePageMenuId(info.menuItemId)) {
    await handleSaveWebPage(tab);
    return;
  }

  if (isCloneSiteMenuId(info.menuItemId)) {
    await handleCloneSite(tab);
    return;
  }

  if (isShareAiMenuId(info.menuItemId)) {
    const target = info.linkUrl || info.srcUrl || info.pageUrl || tab?.url || "";
    const res = await handleShareVideoToAi(target, tab);
    if (res?.ok) actionFeedback.showSuccessBadge(tab?.id);
    return;
  }

  if (isSubtitlesMenuId(info.menuItemId)) {
    const target = info.linkUrl || info.srcUrl || info.pageUrl || tab?.url || "";
    if (!target) return;
    const detected = detectSupportedMediaUrl(target);
    const res = await handleSendToApp({
      type: "sendToOmniGet",
      url: target,
      platform: detected?.supported ? detected.platform : "generic",
      referer: tab?.url || "",
      subtitleOnly: true,
    });
    if (res?.ok) actionFeedback.showSuccessBadge(tab?.id);
    return;
  }

  const urls = urlsForMenuClick(info);
  if (urls.length === 0) return;

  let sent = 0;
  const draft = isDraftMenuId(info.menuItemId);
  for (const url of urls) {
    const detected = detectSupportedMediaUrl(url);
    const cachedHeaders = await resolveHeadersForUrl(url, cookieHeaderForUrl);
    const result = await handleSendToApp({
      type: "sendToOmniGet",
      url,
      platform: detected?.supported ? detected.platform : "generic",
      referer: tab?.url || "",
      headers: cachedHeaders || undefined,
      draft,
      skipPageMeta: url !== tab?.url,
    });
    if (result.ok) sent++;
  }

  if (sent > 0) {
    actionFeedback.showSuccessBadge(tab?.id);
  }
});

chrome.runtime.onStartup.addListener(() => {
  clearLegacyAutoPairAlarm();
  refreshActiveTab().catch(() => {});
  void syncOpenTabsOnStartup();
});

if (chrome.commands && chrome.commands.onCommand) {
  chrome.commands.onCommand.addListener(async (command) => {
    if (command !== "send-to-omniget") return;
    try {
      const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
      if (!tab?.url) return;
      const course = detectCoursePage(tab.url);
      if (course) {
        const result = await handleOpenCourseInOmniGet({ url: tab.url, title: tab.title, domains: course.domains }, tab);
        if (result?.ok && tab.id !== undefined) actionFeedback.showSuccessBadge(tab.id);
        return;
      }
      const detected = detectSupportedMediaUrl(tab.url);
      if (detected?.supported) {
        const result = await handleSendToApp({
          type: "sendToOmniGet",
          url: tab.url,
          platform: detected.platform,
          referer: tab.url,
        });
        if (result?.ok && tab.id !== undefined) {
          actionFeedback.showSuccessBadge(tab.id);
        }
        return;
      }
      if (chrome.action && typeof chrome.action.openPopup === "function") {
        try { await chrome.action.openPopup(); } catch {}
      }
    } catch (error) {
      console.error("[OmniGet] command handler failed:", error);
    }
  });
}

chrome.tabs.onActivated.addListener(() => {
  refreshActiveTab().catch(() => {});
});

chrome.tabs.onUpdated.addListener((tabId, changeInfo, tab) => {
  if (!changeInfo.url && !changeInfo.status) {
    return;
  }
  if (!tab?.url) {
    return;
  }
  refreshTabAction(tabId, tab).catch((error) => {
    console.error("[OmniGet] Failed to refresh tab action:", error);
  });
});

chrome.windows.onFocusChanged.addListener((windowId) => {
  if (windowId !== chrome.windows.WINDOW_ID_NONE) {
    refreshActiveTab().catch(() => {});
  }
});

async function updateLiveQueueBadge(items) {
  const list = Array.isArray(items) ? items : [];
  const active = list.filter((i) => i?.status?.type === "Active");
  if (active.length > 0) {
    const pcts = active.map((i) => Number(i.percent)).filter((n) => Number.isFinite(n));
    if (pcts.length > 0) {
      const avg = pcts.reduce((a, b) => a + b, 0) / pcts.length;
      await updateActionProgressRing(avg).catch(() => {});
    }
    try {
      await chrome.action.setBadgeText({ text: String(active.length) });
      await chrome.action.setBadgeBackgroundColor({ color: "#F04E23" });
    } catch {}
    return;
  }
  try {
    await chrome.action.setBadgeText({ text: "" });
  } catch {}
  await refreshActiveTab().catch(() => {});
}

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  if (msg.type === "getBridgeStatus") {
    getBridgeStatus()
      .then((res) => sendResponse(res))
      .catch(() => sendResponse({ running: false, paired: false, endpoint: "", version: null }));
    return true;
  }

  if (msg.type === "launchOmniGet") {
    (async () => {
      const opened = await openOmnigetScheme("omniget://wake");
      if (!opened.ok) {
        sendResponse({ ok: false, reason: opened.reason });
        return;
      }
      const online = await scheduleWakeAndFlush();
      sendResponse(online);
    })().catch(() => sendResponse({ ok: false, reason: "error" }));
    return true;
  }

  if (msg.type === "fetchExtensionRules") {
    fetchExtensionRules()
      .then((res) => sendResponse(res))
      .catch(() => sendResponse({ ok: false }));
    return true;
  }

  if (msg.type === "openCourseInOmniGet") {
    chrome.tabs.query({ active: true, currentWindow: true }, (tabs) => {
      handleOpenCourseInOmniGet(msg, tabs[0] || sender?.tab).then(sendResponse);
    });
    return true;
  }

  if (msg.type === "checkUrlDownloaded") {
    checkDownloadedViaBridge(msg.url)
      .then((res) => sendResponse(res))
      .catch(() => sendResponse({ ok: false, downloaded: false }));
    return true;
  }

  if (msg.type === "lookupVideoFormats") {
    (async () => {
      const targetUrl = msg.url || sender?.tab?.url || "";
      if (!targetUrl || isStoreExcludedUrl(targetUrl)) {
        sendResponse({ ok: false, reason: "unsupported" });
        return;
      }
      const cachedHeaders = await resolveHeadersForUrl(targetUrl, cookieHeaderForUrl).catch(() => null);
      const allowSignIn = await isSiteSignInEnabled(msg.referer || targetUrl).catch(() => true);
      const headers = allowSignIn ? cachedHeaders : stripCredentialHeaders(cachedHeaders);
      const cookies = allowSignIn
        ? await collectCookiesForTransfer({
            urls: [targetUrl, msg.referer].filter(Boolean),
            topLevelUrl: msg.referer || targetUrl,
            storeId: sender?.tab?.cookieStoreId || null,
            sentCookieHeader: headers?.Cookie || headers?.cookie || "",
            sentCookieUrl: targetUrl,
          }).catch(() => [])
        : [];
      const res = await lookupVideoFormats({
        url: targetUrl,
        referer: msg.referer || sender?.tab?.url || undefined,
        headers: headers || undefined,
        cookies: cookies.length > 0 ? cookies : undefined,
      });
      sendResponse(res);
    })().catch(() => sendResponse({ ok: false, reason: "lookup-failed" }));
    return true;
  }

  if (msg.type === "getOverlayConfig") {
    sendResponse({
      enabled: isVideoOverlayEnabled(),
      hideInFullscreen: isOverlayHideInFullscreen(),
      storeExcluded: isStoreExcludedUrl(msg.url || sender?.tab?.url || ""),
    });
    return false;
  }

  if (msg.type === "setVideoOverlayPrefs") {
    setOverlayHideInFullscreen(msg.hideInFullscreen)
      .then((hide) => sendResponse({ ok: true, hideInFullscreen: hide }))
      .catch(() => sendResponse({ ok: false, hideInFullscreen: isOverlayHideInFullscreen() }));
    return true;
  }

  if (msg.type === "getOverlayMediaInfo") {
    const tabId = sender?.tab?.id;
    const pageUrl = msg.pageUrl || sender?.tab?.url || "";
    const mediaMap = pageUrl ? getDetectedMediaForUrl(pageUrl) : (typeof tabId === "number" ? getDetectedMedia(tabId) : new Map());
    const subtitles = pageUrl ? getDetectedSubtitlesForUrl(pageUrl) : (typeof tabId === "number" ? getDetectedSubtitles(tabId) : []);
    sendResponse({
      media: Array.from(mediaMap.values()).sort((a, b) => b.detectedAt - a.detectedAt),
      subtitles,
    });
    return false;
  }

  if (msg.type === "saveWebPage") {
    chrome.tabs.query({ active: true, currentWindow: true }, (tabs) => {
      handleSaveWebPage(tabs[0]).then((res) => sendResponse(res));
    });
    return true;
  }

  if (msg.type === "cloneSiteOffline") {
    chrome.tabs.query({ active: true, currentWindow: true }, (tabs) => {
      handleCloneSite(tabs[0]).then((res) => sendResponse(res));
    });
    return true;
  }

  if (msg.type === "shareVideoToAi") {
    chrome.tabs.query({ active: true, currentWindow: true }, (tabs) => {
      const target = msg.url || tabs[0]?.url || "";
      handleShareVideoToAi(target, tabs[0]).then((res) => sendResponse(res));
    });
    return true;
  }

  if (msg.type === "downloadSubtitles") {
    const target = msg.url || sender?.tab?.url || "";
    const detected = detectSupportedMediaUrl(target);
    handleSendToApp({
      type: "sendToOmniGet",
      url: target,
      platform: detected?.supported ? detected.platform : "generic",
      referer: msg.referer || sender?.tab?.url || "",
      title: msg.title || sender?.tab?.title || "",
      subtitleOnly: true,
    }).then((res) => sendResponse(res));
    return true;
  }

  if (msg.type === "sendImageBatch") {
    const urls = Array.isArray(msg.urls) ? msg.urls.slice(0, 50) : [];
    Promise.all(
      urls.map((url) =>
        handleSendToApp({
          type: "sendToOmniGet",
          url,
          platform: "direct_file",
          referer: msg.referer || sender?.tab?.url || "",
          title: msg.title || sender?.tab?.title || "",
          mediaType: "image",
        })
      )
    )
      .then((results) => sendResponse({ ok: results.some((r) => r?.ok), count: results.filter((r) => r?.ok).length }))
      .catch(() => sendResponse({ ok: false }));
    return true;
  }

  if (msg.type === "openLoginHandoff" && msg.token) {
    const url = chrome.runtime.getURL(`pages/login-handoff.html#${encodeURIComponent(msg.token)}`);
    chrome.tabs.create({ url }, () => sendResponse({ ok: true }));
    return true;
  }

  if (msg.type === "getDetectedMedia") {
    (async () => {
      const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
      const tabId = tab?.id;
      const pageUrl = tab?.url || "";
      if (!tabId) {
        sendResponse({ media: [], subtitles: [], snifferEnabled: isSnifferEnabled() });
        return;
      }

      const media = pageUrl ? getDetectedMediaForUrl(pageUrl) : getDetectedMedia(tabId);
      const subtitles = pageUrl ? getDetectedSubtitlesForUrl(pageUrl) : getDetectedSubtitles(tabId);
      const list = Array.from(media.values()).sort((a, b) => b.detectedAt - a.detectedAt);
      const pageDetected = detectSupportedMediaUrl(pageUrl);
      const courseDetected = detectCoursePage(pageUrl);
      await loadPausedSites().catch(() => {});
      const lastDeclined = await getLastDeclined().catch(() => null);

      sendResponse({
        media: list,
        subtitles,
        pageDetected,
        courseDetected,
        snifferEnabled: isSnifferEnabled(),
        takeoverEnabled: getTakeoverConfig().enabled,
        sitePaused: isSitePaused(pageUrl),
        lastDeclined,
        tabUrl: pageUrl,
        tabId,
        cookieStoreId: tab?.cookieStoreId || null,
      });
    })().catch(() => sendResponse({ media: [], subtitles: [], snifferEnabled: isSnifferEnabled() }));
    return true;
  }

  if (msg.type === "setPausedSite") {
    setSitePaused(msg.url || msg.host, Boolean(msg.paused))
      .then((paused) => sendResponse({ ok: true, paused }))
      .catch(() => sendResponse({ ok: false, paused: false }));
    return true;
  }

  if (msg.type === "clearLastDeclined") {
    clearLastDeclined()
      .then(() => sendResponse({ ok: true }))
      .catch(() => sendResponse({ ok: false }));
    return true;
  }

  if (msg.type === "getH264") {
    sendResponse({ enabled: isH264Enabled(), block60: isBlock60(), available: !STORE_BUILD });
    return false;
  }

  if (msg.type === "toggleH264") {
    setH264(msg.enabled, msg.block60).then((r) => sendResponse(r)).catch(() => sendResponse({ enabled: isH264Enabled(), block60: isBlock60() }));
    return true;
  }

  if (msg.type === "toggleSniffer") {
    setSnifferEnabled(msg.enabled).then((result) => {
      const effective = isSnifferEnabled();
      if (effective) void syncLinkGuardRegistration(getTakeoverConfig());
      sendResponse({
        ok: result?.ok !== false,
        enabled: effective,
        reason: result?.reason,
      });
    });
    return true;
  }

  if (msg.type === "sendToOmniGet") {
    handleSendToApp(msg, sender?.tab).then(sendResponse);
    return true;
  }

  if (msg.type === "deep-search-media") {
    const tabId = sender?.tab?.id;
    if (typeof tabId !== "number") return false;
    if (shouldSkipDeepSearch(msg.pageUrl)) return false;
    const entry = {
      url: msg.url,
      contentType: msg.format === "dash" ? "application/dash+xml" : "application/x-mpegurl",
      contentLength: 0,
      mediaType: msg.format === "dash" ? "dash" : "hls",
      sizeText: "",
      detectedAt: Date.now(),
      tabId,
      requestHeaders: [],
      responseHeaders: [],
      source: "deep-search",
      hasManifest: Boolean(msg.hasManifest),
      frameId: typeof sender?.frameId === "number" ? sender.frameId : 0,
    };
    recordDetectedMedia(tabId, entry).then((recorded) => {
      if (recorded) onMediaDetected(tabId, entry);
    });
    return false;
  }

  if (msg.type === "getDeepSearch") {
    isDeepSearchSupported()
      .then((supported) => sendResponse({ enabled: isDeepSearchEnabled(), supported }))
      .catch(() => sendResponse({ enabled: false, supported: false }));
    return true;
  }

  if (msg.type === "toggleDeepSearch") {
    setDeepSearchEnabled(msg.enabled)
      .then((result) => sendResponse({
        ok: result?.ok !== false,
        enabled: isDeepSearchEnabled(),
        reason: result?.reason,
      }))
      .catch(() => sendResponse({ ok: false, enabled: isDeepSearchEnabled() }));
    return true;
  }

  if (msg.type === "getTakeoverConfig") {
    Promise.all([loadTakeoverConfig(), hasDownloadsPermission()])
      .then(([config, hasPermission]) => sendResponse({ config, hasPermission }))
      .catch(() => sendResponse({ config: getTakeoverConfig(), hasPermission: false }));
    return true;
  }

  if (msg.type === "saveTakeoverConfig") {
    (async () => {
      const next = msg.config || {};
      if (next.enabled) {
        const granted = await requestDownloadsPermission();
        if (!granted) {
          sendResponse({ ok: false, reason: "permission_denied", config: getTakeoverConfig() });
          return;
        }
      }
      const saved = await saveTakeoverConfig(next);
      if (saved.enabled) ensureTakeoverListener();
      await syncLinkGuardRegistration(saved);
      sendResponse({ ok: true, config: saved });
    })().catch(() => sendResponse({ ok: false, config: getTakeoverConfig() }));
    return true;
  }

  if (msg.type === "bypassUrl") {
    if (getTakeoverConfig().enabled && msg.url) {
      markBypassUrl(msg.url, 8000);
    }
    return false;
  }

  if (msg.type === "bypassModifierPressed") {
    const cfg = getTakeoverConfig();
    if (cfg.enabled && cfg.bypassModifier !== "none" && msg.modifier === cfg.bypassModifier) {
      markBypassActive(4000);
    }
    return false;
  }

  if (msg.type === "handleMagnetClick") {
    handleSendToApp({
      type: "sendToOmniGet",
      url: msg.url,
      platform: "direct_file",
      referer: msg.referer || sender?.tab?.url || "",
      title: msg.title || sender?.tab?.title || "",
      waitForResult: true,
      timeoutMs: TAKEOVER_BRIDGE_TIMEOUT_MS,
      noOfflineFallback: true,
    })
      .then(sendResponse)
      .catch(() => sendResponse({ ok: false }));
    return true;
  }

  if (msg.type === "getVideoOverlay") {
    sendResponse({
      enabled: isVideoOverlayEnabled(),
      hideInFullscreen: isOverlayHideInFullscreen(),
    });
    return false;
  }

  if (msg.type === "toggleVideoOverlay") {
    setVideoOverlayEnabled(Boolean(msg.enabled))
      .then((result) => sendResponse({
        ok: result?.ok !== false,
        enabled: isVideoOverlayEnabled(),
        hideInFullscreen: isOverlayHideInFullscreen(),
        reason: result?.reason,
      }))
      .catch(() => sendResponse({ ok: false, enabled: isVideoOverlayEnabled() }));
    return true;
  }

  if (msg.type === "updateQueueBadge") {
    void updateLiveQueueBadge(msg.items);
    return false;
  }

  if (msg.type === "getBridgeQueue") {
    fetchQueueViaBridge()
      .then((res) => {
        if (res.ok) {
          void updateLiveQueueBadge(res.items);
          flushOfflinePayloads().catch(() => {});
        }
        sendResponse(res);
      })
      .catch(() => sendResponse({ ok: false, items: [] }));
    return true;
  }

  if (msg.type === "queueAction") {
    sendQueueActionViaBridge(msg.id, msg.action, { deleteFile: Boolean(msg.deleteFile) })
      .then(sendResponse)
      .catch(() => sendResponse({ ok: false }));
    return true;
  }

  if (msg.type === "scanPageImages") {
    (async () => {
      const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
      if (!tab?.id || !chrome.scripting?.executeScript) {
        sendResponse({ ok: false, images: [] });
        return;
      }
      const results = await chrome.scripting.executeScript({
        target: { tabId: tab.id },
        func: (minSize) => {
          const seen = new Map();
          const base = document.baseURI || location.href;
          const add = (raw, w = 0, h = 0, alt = "") => {
            if (!raw || typeof raw !== "string") return;
            const t = raw.trim();
            if (!t || t.startsWith("data:") || t.startsWith("blob:")) return;
            try {
              const u = new URL(t, base);
              if (u.protocol !== "http:" && u.protocol !== "https:") return;
              if (w > 0 && h > 0 && Math.max(w, h) < minSize) return;
              const prev = seen.get(u.href);
              if (!prev || w * h > prev.width * prev.height) {
                seen.set(u.href, { url: u.href, width: w, height: h, alt: (alt || "").slice(0, 80) });
              }
            } catch {}
          };
          for (const img of document.querySelectorAll("img")) {
            add(img.currentSrc || img.src, img.naturalWidth || img.width || 0, img.naturalHeight || img.height || 0, img.alt || "");
          }
          for (const a of document.querySelectorAll("a[href]")) {
            const href = a.getAttribute("href") || "";
            if (/\.(?:jpe?g|png|webp|gif|avif)(?:[?#]|$)/i.test(href)) add(href, 0, 0, a.textContent?.trim() || "");
          }
          return [...seen.values()].sort((a, b) => (b.width * b.height) - (a.width * a.height)).slice(0, 200);
        },
        args: [Number(msg.minSize) || 100],
      });
      sendResponse({ ok: true, images: results?.[0]?.result || [], tabUrl: tab.url || "" });
    })().catch(() => sendResponse({ ok: false, images: [] }));
    return true;
  }
});

async function fetchManifestText(tabId, frameId, url) {
  if (typeof tabId !== "number") return null;
  try {
    const options = typeof frameId === "number" ? { frameId } : undefined;
    const response = await chrome.tabs.sendMessage(tabId, { type: "getManifestText", url }, options);
    const text = response?.text;
    return typeof text === "string" && text !== "" ? text : null;
  } catch {
    return null;
  }
}

function onMediaDetected(tabId, _entry) {
  if (!isSnifferEnabled()) return;
  updateBadge(tabId);
  const pageKey = getPageKeyForTab(tabId);
  if (!pageKey) return;
  const count = getMediaCountForPage(pageKey);
  chrome.runtime.sendMessage({
    type: "media-detected",
    pageKey,
    count,
  }).catch(() => {});
}

function updateBadge(tabId) {
  const count = getMediaCount(tabId);
  chrome.action.setBadgeText({
    tabId,
    text: count > 0 ? String(count) : "",
  }).catch(() => {});
  chrome.action.setBadgeBackgroundColor({
    tabId,
    color: "#F04E23",
  }).catch(() => {});
}

async function cookieHeaderForUrl(url) {
  const list = await chrome.cookies.getAll({ url });
  return list.map((c) => `${c.name}=${c.value}`).join("; ");
}

async function handleSendToApp(msg, senderTab = null) {
  const url = msg.url;
  const platform = msg.platform || "generic";

  if (isStoreExcludedUrl(url) || isStoreExcludedPlatform(platform)) {
    return { ok: false, reason: "store_excluded", error: "This site is not available in the Chrome Web Store version" };
  }

  let pageTitle = "";
  let pageThumbnail = "";
  let activeTab = senderTab;
  if (!msg.skipPageMeta || !activeTab) {
    try {
      const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
      if (!activeTab) activeTab = tab || null;
      if (!msg.skipPageMeta) {
        pageTitle = tab?.title || "";
        pageThumbnail = tab?.favIconUrl || "";
      }
    } catch {}
  }

  let cookies = null;
  const allowSignIn = await isSiteSignInEnabled(msg.referer || msg.pageUrl || url).catch(() => true);
  const headers = allowSignIn ? msg.headers : stripCredentialHeaders(msg.headers);
  const audioHeaders = allowSignIn ? msg.audioHeaders : stripCredentialHeaders(msg.audioHeaders);
  const storeId = msg.cookieStoreId || activeTab?.cookieStoreId || null;

  if (allowSignIn) {
    try {
      const platformDomainsMap = await loadPlatformCookieDomains();
      const platformDomains = platformDomainsMap[platform] || [];
      const hops = Array.isArray(msg.redirectHops) ? msg.redirectHops : getRedirectHops(msg.finalUrl || url);
      const sentCookieHeader = headers?.Cookie || headers?.cookie || "";
      const collected = await collectCookiesForTransfer({
        urls: [url, ...hops, msg.finalUrl, msg.frameUrl, msg.pageUrl, msg.referer].filter(Boolean),
        domains: [...platformDomains, ...(Array.isArray(msg.domains) ? msg.domains : [])],
        topLevelUrl: msg.pageUrl || msg.referer || activeTab?.url || url,
        storeId,
        sentCookieHeader,
        sentCookieUrl: msg.finalUrl || url,
      });
      if (collected.length > 0) {
        cookies = collected;
      }
    } catch {}
  }

  const message = { type: "enqueue", url, protocolVersion: PROTOCOL_VERSION };
  if (cookies) message.cookies = cookies;
  if (msg.referer) message.referer = msg.referer;
  if (msg.title) message.title = msg.title;
  else if (pageTitle) message.title = pageTitle;
  if (msg.thumbnail) message.thumbnail = msg.thumbnail;
  else if (pageThumbnail) message.thumbnail = pageThumbnail;
  if (msg.mediaType) message.mediaType = msg.mediaType;
  if (msg.hasManifest) {
    let tabId = msg.tabId;
    if (typeof tabId !== "number") {
      tabId = activeTab?.id;
    }
    const manifestText = await fetchManifestText(tabId, msg.frameId, url);
    if (manifestText) {
      message.manifestText = manifestText;
    } else if (isSyntheticManifestUrl(url)) {
      return { ok: false, reason: "manifest_gone" };
    }
  }
  if (msg.contentType) message.contentType = msg.contentType;
  if (headers) message.headers = headers;
  if (msg.audioUrl) message.audioUrl = msg.audioUrl;
  if (audioHeaders) message.audioHeaders = audioHeaders;
  if (typeof msg.draft === "boolean") message.draft = msg.draft;
  if (msg.filename) message.filename = msg.filename;
  if (typeof msg.size === "number" && msg.size > 0) message.size = msg.size;
  if (Array.isArray(msg.decryptionKeys) && msg.decryptionKeys.length > 0) {
    message.decryptionKeys = msg.decryptionKeys;
  }
  if (typeof msg.openApp === "boolean") message.openApp = msg.openApp;
  if (msg.finalUrl) message.finalUrl = msg.finalUrl;
  if (msg.expectedMime) message.expectedMime = msg.expectedMime;
  if (typeof msg.expectedSize === "number" && msg.expectedSize > 0) message.expectedSize = msg.expectedSize;
  if (typeof msg.postBody === "string" && msg.postBody.length > 0) message.postBody = msg.postBody;
  if (typeof msg.postType === "string" && msg.postType.length > 0) message.postType = msg.postType;
  if (typeof msg.startSeconds === "number" && msg.startSeconds > 0) message.startSeconds = Math.floor(msg.startSeconds);
  if (typeof msg.formatId === "string" && msg.formatId) message.formatId = msg.formatId;
  if (typeof msg.downloadMode === "string" && msg.downloadMode) message.downloadMode = msg.downloadMode;
  if (typeof msg.action === "string" && msg.action) message.action = msg.action;
  if (msg.subtitleOnly) message.subtitleOnly = true;
  if (msg.shareToAi) message.shareToAi = true;
  if (msg.waitForResult) message.waitForResult = true;

  if (Array.isArray(msg.subtitles) && msg.subtitles.length > 0) {
    message.subtitles = msg.subtitles
      .map((s) => (typeof s === "string" ? s : s?.url))
      .filter((u) => typeof u === "string" && /^https?:\/\//i.test(u));
  } else if (msg.mediaType && msg.mediaType !== "image" && msg.mediaType !== "subtitle") {
    const pageSubs = getDetectedSubtitlesForUrl(msg.referer || msg.pageUrl || "");
    if (pageSubs.length > 0) {
      message.subtitles = pageSubs.map((s) => s.url);
    }
  }

  message.pageUrl = msg.pageUrl || msg.referer || "";
  message.userAgent = navigator.userAgent;

  try {
    await chrome.storage.local.set({
      last_download_metadata: {
        url,
        referer: msg.referer || "",
        headers: headers || {},
        cookies: cookies || [],
        userAgent: navigator.userAgent,
        timestamp: Date.now(),
      },
    }).catch(() => {});
  } catch {}

  const cookieSummary = summarizeCookies(cookies);

  const bridgeResult = await sendViaBridge(message, {
    timeoutMs: typeof msg.timeoutMs === "number" ? msg.timeoutMs : undefined,
  });
  if (bridgeResult?.ok) {
    flushOfflinePayloads().catch(() => {});
    return {
      ok: true,
      viaBridge: true,
      action: bridgeResult.action,
      downloadId: bridgeResult.downloadId,
      cookieSummary,
    };
  }

  if (msg.noOfflineFallback) {
    return {
      ok: false,
      reason: bridgeResult?.reason || "bridge-declined",
      error: bridgeResult?.message || "OmniGet could not accept this download",
    };
  }

  // WHY: When paired and OmniGet is closed, buffer once and wake via omniget://wake only (never also open omniget://<url>, which causes duplicate downloads).
  if (bridgeResult?.reason === "fetch-failed") {
    const cfg = await loadBridgeConfig().catch(() => ({ token: "" }));
    if (cfg.token) {
      await bufferOfflinePayload(message);
      const wakeResult = await openOmnigetScheme("omniget://wake");
      if (wakeResult?.ok) {
        void scheduleWakeAndFlush();
        return {
          ok: true,
          viaWake: true,
          buffered: true,
          cookieSummary,
          bridgeReason: "fetch-failed",
        };
      }
      return {
        ok: false,
        reason: wakeResult?.reason || "fetch-failed",
        error: wakeResult?.message || "OmniGet is not reachable",
        bridgeReason: "fetch-failed",
        schemeReason: wakeResult?.reason,
      };
    }
  }

  const schemeResult = await openOmnigetScheme(url);
  if (schemeResult?.ok) {
    return { ok: true, viaScheme: true, cookieSummary, bridgeReason: bridgeResult?.reason };
  }
  return {
    ok: false,
    reason: bridgeResult?.reason || schemeResult?.reason,
    error: bridgeResult?.message || schemeResult?.message || "OmniGet is not reachable",
    bridgeReason: bridgeResult?.reason,
    schemeReason: schemeResult?.reason,
  };
}

async function refreshActiveTab() {
  const [tab] = await chrome.tabs.query({
    active: true,
    lastFocusedWindow: true,
  });

  if (tab?.id !== undefined) {
    await refreshTabAction(tab.id, tab);
  }
}

async function refreshTabAction(tabId, tab) {
  if (!tab?.url) {
    return;
  }

  const detected = detectSupportedMediaUrl(tab.url);
  const course = detectCoursePage(tab.url);
  const supported = Boolean(detected?.supported || course);
  const mediaCount = getMediaCount(tabId);

  try {
    const iconSet = supported ? ACTIVE_ICON_PATHS : INACTIVE_ICON_PATHS;
    await chrome.action.setIcon({ tabId, path: getIconPath(iconSet) });
  } catch (error) {
    if (isTabGoneError(error)) return;
  }

  if (mediaCount > 0) {
    updateBadge(tabId);
  } else {
    try { await actionFeedback.clearBadge(tabId); } catch {}
  }
}

function isTabGoneError(error) {
  const msg = error instanceof Error ? error.message : String(error);
  return msg.includes("No tab with id");
}

const COOKIE_AUTO_CAPTURE_DEBOUNCE_MS = 1500;
const COOKIE_AUTO_CAPTURE_MIN_INTERVAL_MS = 60_000;
const cookieDebounceTimers = new Map();

async function loadCookieLastSentMap() {
  try {
    const data = await chrome.storage?.session?.get?.(COOKIE_LAST_SENT_SESSION_KEY);
    const map = data?.[COOKIE_LAST_SENT_SESSION_KEY];
    return map && typeof map === "object" ? map : {};
  } catch {
    return {};
  }
}

async function recordCookieLastSent(platform, ts = Date.now()) {
  try {
    const map = await loadCookieLastSentMap();
    map[platform] = ts;
    await chrome.storage?.session?.set?.({ [COOKIE_LAST_SENT_SESSION_KEY]: map });
  } catch {}
}

const TRACKED_COOKIE_NAMES = new Set([
  "__Secure-3PAPISID",
  "__Secure-1PAPISID",
  "__Secure-3PSID",
  "__Secure-1PSID",
  "SAPISID",
  "SID",
  "HSID",
  "SSID",
  "APISID",
  "LOGIN_INFO",
  "VISITOR_INFO1_LIVE",
  "PREF",
  "sessionid",
  "ds_user_id",
  "ig_did",
  "auth_token",
  "ct0",
  "kp",
  "tt_webid",
  "twid",
  "loid",
  "edgebucket",
  "oauth_token",
  "sc_anonymous_id",
  "moe_uuid",
  "datadome",
  "skylab_next_access_token_v4",
  "skylab_next_refresh_token_v4",
  "access_token",
  "dj_session_id",
  "csrftoken",
  "cf_clearance",
  "CAUTH",
]);

const TRACKED_DOMAIN_SUFFIXES = [
  ".youtube.com",
  ".google.com",
  ".instagram.com",
  ".tiktok.com",
  ".x.com",
  ".twitter.com",
  ".reddit.com",
  ".twitch.tv",
  ".vimeo.com",
  ".bilibili.com",
  ".pinterest.com",
  ".bsky.app",
  ".bsky.social",
  ".telegram.org",
  ".soundcloud.com",
  ".udemy.com",
  ".hotmart.com",
  ".hotmart.club",
  ".courseflix.net",
  ".kiwify.com.br",
  ".teachable.com",
  ".kajabi.com",
  ".coursera.org",
];

function platformForDomain(domain) {
  const d = (domain || "").toLowerCase().replace(/^\./, "");
  if (d === "youtube.com" || d.endsWith(".youtube.com") || d === "google.com" || d.endsWith(".google.com")) return "youtube";
  if (d === "instagram.com" || d.endsWith(".instagram.com") || d.endsWith(".cdninstagram.com")) return "instagram";
  if (d === "tiktok.com" || d.endsWith(".tiktok.com")) return "tiktok";
  if (d === "x.com" || d.endsWith(".x.com") || d === "twitter.com" || d.endsWith(".twitter.com")) return "twitter";
  if (d === "reddit.com" || d.endsWith(".reddit.com")) return "reddit";
  if (d === "twitch.tv" || d.endsWith(".twitch.tv")) return "twitch";
  if (d === "vimeo.com" || d.endsWith(".vimeo.com")) return "vimeo";
  if (d === "bilibili.com" || d.endsWith(".bilibili.com")) return "bilibili";
  if (d === "pinterest.com" || d.endsWith(".pinterest.com")) return "pinterest";
  if (d === "bsky.app" || d.endsWith(".bsky.app") || d.endsWith(".bsky.social")) return "bluesky";
  if (d === "telegram.org" || d.endsWith(".telegram.org")) return "telegram";
  if (d === "soundcloud.com" || d.endsWith(".soundcloud.com")) return "soundcloud";
  if (d === "udemy.com" || d.endsWith(".udemy.com")) return "udemy";
  if (d === "hotmart.com" || d.endsWith(".hotmart.com") || d === "hotmart.club" || d.endsWith(".hotmart.club")) return "hotmart";
  if (d === "courseflix.net" || d.endsWith(".courseflix.net")) return "courseflix";
  if (d === "kiwify.com.br" || d.endsWith(".kiwify.com.br")) return "kiwify";
  if (d === "teachable.com" || d.endsWith(".teachable.com")) return "teachable";
  if (d === "kajabi.com" || d.endsWith(".kajabi.com")) return "kajabi";
  if (d === "coursera.org" || d.endsWith(".coursera.org")) return "coursera";
  return null;
}

function shouldTrackCookieDomain(domain) {
  if (!domain) return false;
  const d = domain.toLowerCase();
  for (const suffix of TRACKED_DOMAIN_SUFFIXES) {
    if (d === suffix.slice(1) || d.endsWith(suffix)) return true;
  }
  return false;
}

function debounceCookieCapture(platform) {
  if (cookieDebounceTimers.has(platform)) {
    clearTimeout(cookieDebounceTimers.get(platform));
  }
  const timer = setTimeout(() => {
    cookieDebounceTimers.delete(platform);
    void capturePlatformCookies(platform);
  }, COOKIE_AUTO_CAPTURE_DEBOUNCE_MS);
  cookieDebounceTimers.set(platform, timer);
}

async function capturePlatformCookies(platform, force = false) {
  if (isStoreExcludedPlatform(platform)) return { ok: false, reason: "store_excluded" };
  const cfg = await loadBridgeConfig().catch(() => ({ token: "" }));
  if (!cfg.token) return { ok: false, reason: "missing-token" };

  const sentMap = await loadCookieLastSentMap();
  const lastSent = Number(sentMap[platform]) || 0;
  if (!force && Date.now() - lastSent < COOKIE_AUTO_CAPTURE_MIN_INTERVAL_MS) {
    return { ok: false, reason: "throttled" };
  }
  await recordCookieLastSent(platform, Date.now());

  let cookies = null;
  try {
    cookies = await extractCookiesForPlatform(platform);
  } catch (e) {
    return { ok: false, reason: "extract_failed", error: e.message };
  }
  if (!cookies || cookies.length === 0) {
    return { ok: false, reason: "no_cookies" };
  }

  const response = await sendCookiesViaBridge(cookies);
  if (response.ok) {
    return { ok: true, count: cookies.length, response };
  }
  return { ok: false, reason: response.reason ?? "bridge_failed", response };
}

// WHY: Only sync open tracked tabs once per browser startup when already paired and OmniGet is reachable (no 12-platform flood on MV3 wake).
async function syncOpenTabsOnStartup() {
  if (!chrome.tabs?.query) return;
  try {
    const status = await getBridgeStatus();
    if (!status.running || !status.paired) return;
    const tabs = await chrome.tabs.query({});
    const seen = new Set();
    for (const tab of tabs) {
      if (!tab.url) continue;
      let host;
      try {
        host = new URL(tab.url).hostname;
      } catch {
        continue;
      }
      const platform = platformForDomain(host);
      if (!platform || isStoreExcludedPlatform(platform) || seen.has(platform)) continue;
      seen.add(platform);
      void capturePlatformCookies(platform, false);
    }
  } catch {}
}

if (chrome.cookies?.onChanged) {
  chrome.cookies.onChanged.addListener((change) => {
    const cookie = change.cookie;
    if (!cookie) return;
    if (!TRACKED_COOKIE_NAMES.has(cookie.name)) return;
    if (!shouldTrackCookieDomain(cookie.domain)) return;
    const platform = platformForDomain(cookie.domain);
    if (!platform || isStoreExcludedPlatform(platform)) return;
    debounceCookieCapture(platform);
  });
}

if (chrome.tabs?.onUpdated) {
  chrome.tabs.onUpdated.addListener((_tabId, changeInfo, tab) => {
    if (changeInfo.status !== "complete") return;
    if (!tab?.url) return;
    let host;
    try {
      host = new URL(tab.url).hostname;
    } catch {
      return;
    }
    if (!shouldTrackCookieDomain(host)) return;
    const platform = platformForDomain(host);
    if (!platform || isStoreExcludedPlatform(platform)) return;
    debounceCookieCapture(platform);
  });
}
