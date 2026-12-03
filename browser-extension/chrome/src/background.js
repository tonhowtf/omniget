import { extractCookiesForPlatform } from "./cookies.js";
import { detectSupportedMediaUrl } from "./detect.js";
import { createActionFeedbackController } from "./action-feedback.js";
import { registerSnifferListeners, getMediaCount, getMediaCountForPage, getDetectedMedia, getDetectedMediaForUrl, getPageKeyForTab, recordDetectedMedia, restoreMedia } from "./media-sniffer.js";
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
} from "./download-takeover.js";
import {
  loadVideoOverlayState,
  isVideoOverlayEnabled,
  setVideoOverlayEnabled,
} from "./media-overlay-toggle.js";
import { updateActionProgressRing } from "./icon-progress.js";
import {
  sendViaBridge,
  sendCookiesViaBridge,
  fetchQueueViaBridge,
  sendQueueActionViaBridge,
  bufferOfflinePayload,
  flushOfflinePayloads,
  checkDownloadedViaBridge,
  savePageViaBridge,
  saveSiteViaBridge,
  shareToAiViaBridge,
} from "./bridge-client.js";

const LEGACY_AUTOPAIR_ALARM = "omniget-autopair";

function clearLegacyAutoPairAlarm() {
  try {
    Promise.resolve(chrome.alarms?.clear?.(LEGACY_AUTOPAIR_ALARM)).catch(() => {});
  } catch {}
}

const INSTALL_URL = "https://getomniget.com/download";
const PROTOCOL_VERSION = 1;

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
loadTakeoverConfig().then(() => ensureTakeoverListener()).catch(() => {});
loadVideoOverlayState().catch(() => {});
restoreMedia().catch(() => {});
flushOfflinePayloads().catch(() => {});

let takeoverListenerAttached = false;
function ensureTakeoverListener() {
  if (takeoverListenerAttached) return;
  if (!chrome.downloads?.onCreated) return;
  takeoverListenerAttached = true;
  chrome.downloads.onCreated.addListener(async (item) => {
    const config = getTakeoverConfig();
    const verdict = shouldInterceptDownload(item, config);
    if (!verdict.intercept) return;
    const cachedHeaders = await resolveHeadersForUrl(verdict.url, cookieHeaderForUrl);
    const res = await handleSendToApp({
      type: "sendToOmniGet",
      url: verdict.url,
      platform: "direct_file",
      referer: item.referrer || "",
      filename: verdict.filename || undefined,
      size: verdict.size || undefined,
      headers: cachedHeaders || undefined,
      skipPageMeta: true,
    });
    if (res?.ok) {
      try { await chrome.downloads.cancel(item.id); } catch {}
      try { await chrome.downloads.erase({ id: item.id }); } catch {}
    }
  });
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
});

if (chrome.commands && chrome.commands.onCommand) {
  chrome.commands.onCommand.addListener(async (command) => {
    if (command !== "send-to-omniget") return;
    try {
      const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
      if (!tab?.url) return;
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

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  if (msg.type === "checkUrlDownloaded") {
    checkDownloadedViaBridge(msg.url)
      .then((res) => sendResponse(res))
      .catch(() => sendResponse({ ok: false, downloaded: false }));
    return true;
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
    chrome.tabs.query({ active: true, currentWindow: true }, (tabs) => {
      const tabId = tabs[0]?.id;
      const pageUrl = tabs[0]?.url;
      if (!tabId) { sendResponse({ media: [], snifferEnabled: isSnifferEnabled() }); return; }

      const media = pageUrl
        ? getDetectedMediaForUrl(pageUrl)
        : getDetectedMedia(tabId);
      const list = Array.from(media.values()).sort((a, b) => b.detectedAt - a.detectedAt);

      const pageDetected = detectSupportedMediaUrl(pageUrl);

      sendResponse({
        media: list,
        pageDetected,
        snifferEnabled: isSnifferEnabled(),
        tabUrl: pageUrl,
      });
    });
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
      sendResponse({
        ok: result?.ok !== false,
        enabled: effective,
        reason: result?.reason,
      });
    });
    return true;
  }

  if (msg.type === "sendToOmniGet") {
    handleSendToApp(msg).then(sendResponse);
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
      sendResponse({ ok: true, config: saved });
    })().catch(() => sendResponse({ ok: false, config: getTakeoverConfig() }));
    return true;
  }

  if (msg.type === "bypassModifierPressed") {
    const cfg = getTakeoverConfig();
    if (cfg.enabled && cfg.bypassModifier !== "none" && msg.modifier === cfg.bypassModifier) {
      markBypassActive();
    }
    return false;
  }

  if (msg.type === "getVideoOverlay") {
    sendResponse({ enabled: isVideoOverlayEnabled() });
    return false;
  }

  if (msg.type === "toggleVideoOverlay") {
    setVideoOverlayEnabled(Boolean(msg.enabled))
      .then((result) => sendResponse({ ok: result?.ok !== false, enabled: isVideoOverlayEnabled(), reason: result?.reason }))
      .catch(() => sendResponse({ ok: false, enabled: isVideoOverlayEnabled() }));
    return true;
  }

  if (msg.type === "getBridgeQueue") {
    fetchQueueViaBridge()
      .then((res) => {
        if (res.ok) {
          const active = res.items.filter((i) => i?.status?.type === "Active");
          if (active.length > 0) {
            const pcts = active.map((i) => Number(i.percent)).filter((n) => Number.isFinite(n));
            if (pcts.length > 0) {
              const avg = pcts.reduce((a, b) => a + b, 0) / pcts.length;
              updateActionProgressRing(avg).catch(() => {});
            }
          }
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

async function handleSendToApp(msg) {
  const url = msg.url;
  const platform = msg.platform || "generic";

  if (isStoreExcludedUrl(url) || isStoreExcludedPlatform(platform)) {
    return { ok: false, reason: "store_excluded", error: "This site is not available in the Chrome Web Store version" };
  }

  let pageTitle = "";
  let pageThumbnail = "";
  if (!msg.skipPageMeta) {
    try {
      const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
      pageTitle = tab?.title || "";
      pageThumbnail = tab?.favIconUrl || "";
    } catch {}
  }

  let cookies = null;
  const allowSignIn = await isSiteSignInEnabled(msg.referer || url).catch(() => true);
  const headers = allowSignIn ? msg.headers : stripCredentialHeaders(msg.headers);
  const audioHeaders = allowSignIn ? msg.audioHeaders : stripCredentialHeaders(msg.audioHeaders);
  if (allowSignIn) try {
    const platformCookies = await extractCookiesForPlatform(platform);
    if (platformCookies && platformCookies.length > 0) {
      cookies = platformCookies;
    } else {
      const cookieMap = new Map();

      const cdnCookies = await chrome.cookies.getAll({ url });
      for (const c of cdnCookies) {
        cookieMap.set(`${c.domain}:${c.name}`, c);
      }

      if (msg.referer) {
        try {
          const pageCookies = await chrome.cookies.getAll({ url: msg.referer });
          for (const c of pageCookies) {
            cookieMap.set(`${c.domain}:${c.name}`, c);
          }
        } catch {}
      }

      if (cookieMap.size > 0) {
        cookies = [...cookieMap.values()].map(c => ({
          domain: c.domain,
          httpOnly: c.httpOnly,
          path: c.path,
          secure: c.secure,
          expires: c.expirationDate ? Math.floor(c.expirationDate) : 0,
          name: c.name,
          value: c.value,
          hostOnly: c.hostOnly,
          sameSite: c.sameSite,
        }));
      }
    }
  } catch {}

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
      try {
        const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
        tabId = tab?.id;
      } catch {}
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
  message.pageUrl = msg.referer || "";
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

  const bridgeResult = await sendViaBridge(message);
  if (bridgeResult?.ok) {
    flushOfflinePayloads().catch(() => {});
    return { ok: true, viaBridge: true, cookieSummary };
  }

  if (bridgeResult?.reason === "fetch-failed" && (message.headers || message.audioUrl || message.manifestText || message.draft)) {
    await bufferOfflinePayload(message);
    await openOmnigetScheme("omniget://wake").catch(() => {});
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
  const supported = Boolean(detected?.supported);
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
const cookieLastSentAt = new Map();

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
];

function platformForDomain(domain) {
  const d = (domain || "").toLowerCase();
  if (d.endsWith(".youtube.com") || d.endsWith(".google.com") || d === "youtube.com")
    return "youtube";
  if (d.endsWith(".instagram.com") || d.endsWith(".cdninstagram.com")) return "instagram";
  if (d.endsWith(".tiktok.com")) return "tiktok";
  if (d.endsWith(".x.com") || d.endsWith(".twitter.com")) return "twitter";
  if (d.endsWith(".reddit.com")) return "reddit";
  if (d.endsWith(".twitch.tv")) return "twitch";
  if (d.endsWith(".vimeo.com")) return "vimeo";
  if (d.endsWith(".bilibili.com")) return "bilibili";
  if (d.endsWith(".pinterest.com")) return "pinterest";
  if (d.endsWith(".bsky.app") || d.endsWith(".bsky.social")) return "bluesky";
  if (d.endsWith(".telegram.org")) return "telegram";
  if (d.endsWith(".soundcloud.com") || d === "soundcloud.com") return "soundcloud";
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
  const lastSent = cookieLastSentAt.get(platform) || 0;
  if (!force && Date.now() - lastSent < COOKIE_AUTO_CAPTURE_MIN_INTERVAL_MS) {
    console.debug("[OmniGet] cookie capture throttled", platform);
    return { ok: false, reason: "throttled" };
  }
  cookieLastSentAt.set(platform, Date.now());

  let cookies = null;
  try {
    cookies = await extractCookiesForPlatform(platform);
  } catch (e) {
    console.warn("[OmniGet] cookie extract failed", platform, e);
    return { ok: false, reason: "extract_failed", error: e.message };
  }
  if (!cookies || cookies.length === 0) {
    console.debug("[OmniGet] no cookies for platform", platform);
    return { ok: false, reason: "no_cookies" };
  }

  const response = await sendCookiesViaBridge(cookies);
  if (response.ok) {
    console.info("[OmniGet] cookies exported", platform, cookies.length, response);
    return { ok: true, count: cookies.length, response };
  }
  console.warn("[OmniGet] cookie export failed", platform, response.reason ?? response.message);
  return { ok: false, reason: response.reason ?? "bridge_failed", response };
}

async function scanOpenTabsForCookies() {
  if (!chrome.tabs?.query) return;
  try {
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
      if (!platform || seen.has(platform)) continue;
      seen.add(platform);
      void capturePlatformCookies(platform, true);
    }
    if (seen.size === 0) {
      console.info("[OmniGet] no tracked tabs open at extension load");
    }
  } catch (e) {
    console.warn("[OmniGet] scan tabs failed", e);
  }
}

async function scanAllPlatformsForCookies() {
  if (!chrome.cookies?.getAll) return;
  const allPlatforms = [
    "youtube",
    "instagram",
    "tiktok",
    "twitter",
    "reddit",
    "twitch",
    "vimeo",
    "bilibili",
    "soundcloud",
    "pinterest",
    "bluesky",
    "telegram",
  ];
  for (const platform of allPlatforms) {
    if (isStoreExcludedPlatform(platform)) continue;
    try {
      void capturePlatformCookies(platform, true);
    } catch (e) {
      console.warn(`[OmniGet] proactive capture ${platform} failed`, e);
    }
  }
}

scanOpenTabsForCookies();
scanAllPlatformsForCookies();

if (chrome.runtime?.onStartup) {
  chrome.runtime.onStartup.addListener(() => {
    void scanOpenTabsForCookies();
    void scanAllPlatformsForCookies();
  });
}
if (chrome.runtime?.onInstalled) {
  chrome.runtime.onInstalled.addListener(() => {
    void scanAllPlatformsForCookies();
  });
}

if (chrome.cookies?.onChanged) {
  chrome.cookies.onChanged.addListener((change) => {
    const cookie = change.cookie;
    if (!cookie) return;
    if (!TRACKED_COOKIE_NAMES.has(cookie.name)) return;
    if (!shouldTrackCookieDomain(cookie.domain)) return;
    const platform = platformForDomain(cookie.domain);
    if (!platform) return;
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
    if (!platform) return;
    debounceCookieCapture(platform);
  });
}
