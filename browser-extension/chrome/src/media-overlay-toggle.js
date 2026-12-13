import { getDeepSearchExcludeMatches } from "./deep-search-toggle.js";
import { hasWildcardHostPermission, requestWildcardHostPermission } from "./sniffer-toggle.js";
import { STORE_BUILD } from "./store-policy.js";

export const OVERLAY_STORAGE_KEY = "omniget_video_overlay_enabled";
export const OVERLAY_HIDE_FULLSCREEN_KEY = "omniget_overlay_hide_fullscreen";
export const OVERLAY_DISABLED_SITES_KEY = "omniget_overlay_disabled_sites";

const OVERLAY_SCRIPT_ID = "omniget-video-overlay";
const OVERLAY_SCRIPT_FILE = "src/page-media-overlay.js";
const STORE_YOUTUBE_EXCLUDES = [
  "*://*.youtube.com/*",
  "*://*.youtube-nocookie.com/*",
  "*://youtu.be/*",
];

let enabled = false;
let hideInFullscreen = true;

export function isVideoOverlayEnabled() {
  return enabled;
}

export function isOverlayHideInFullscreen() {
  return hideInFullscreen;
}

export async function setOverlayHideInFullscreen(value) {
  hideInFullscreen = value !== false;
  try {
    await chrome.storage.local.set({ [OVERLAY_HIDE_FULLSCREEN_KEY]: hideInFullscreen });
  } catch {}
  return hideInFullscreen;
}

function buildOverlayExcludeMatches() {
  const list = getDeepSearchExcludeMatches();
  if (!STORE_BUILD) return list;
  const merged = [...STORE_YOUTUBE_EXCLUDES, ...list];
  return [...new Set(merged)].slice(0, 100);
}

export async function registerVideoOverlayScript() {
  if (typeof chrome === "undefined" || !chrome.scripting?.registerContentScripts) return false;
  if (!(await hasWildcardHostPermission())) return false;
  await unregisterVideoOverlayScript();
  const baseSpec = {
    id: OVERLAY_SCRIPT_ID,
    js: [OVERLAY_SCRIPT_FILE],
    matches: ["*://*/*"],
    excludeMatches: buildOverlayExcludeMatches(),
    runAt: "document_idle",
    allFrames: true,
    persistAcrossSessions: true,
  };
  try {
    await chrome.scripting.registerContentScripts([
      { ...baseSpec, matchOriginAsFallback: true },
    ]);
    return true;
  } catch {
    // WHY: Firefox MV3 may reject matchOriginAsFallback; fall back cleanly while preserving allFrames.
    try {
      await chrome.scripting.registerContentScripts([baseSpec]);
      return true;
    } catch {
      return false;
    }
  }
}

export async function unregisterVideoOverlayScript() {
  if (typeof chrome === "undefined" || !chrome.scripting?.unregisterContentScripts) return false;
  try {
    await chrome.scripting.unregisterContentScripts({ ids: [OVERLAY_SCRIPT_ID] });
  } catch {}
  return true;
}

export async function loadVideoOverlayState() {
  try {
    const res = await chrome.storage.local.get([OVERLAY_STORAGE_KEY, OVERLAY_HIDE_FULLSCREEN_KEY]);
    enabled = res?.[OVERLAY_STORAGE_KEY] === true;
    hideInFullscreen = res?.[OVERLAY_HIDE_FULLSCREEN_KEY] !== false;
  } catch {
    enabled = false;
    hideInFullscreen = true;
  }
  if (enabled) {
    const ok = await registerVideoOverlayScript();
    if (!ok) {
      enabled = false;
      try { await chrome.storage.local.set({ [OVERLAY_STORAGE_KEY]: false }); } catch {}
    }
  } else {
    await unregisterVideoOverlayScript();
  }
  return enabled;
}

export async function setVideoOverlayEnabled(value) {
  if (value) {
    const granted = await requestWildcardHostPermission();
    if (!granted) {
      enabled = false;
      try { await chrome.storage.local.set({ [OVERLAY_STORAGE_KEY]: false }); } catch {}
      return { ok: false, reason: "permission_denied" };
    }
    const ok = await registerVideoOverlayScript();
    if (!ok) {
      enabled = false;
      return { ok: false, reason: "register_failed" };
    }
    enabled = true;
    try { await chrome.storage.local.set({ [OVERLAY_STORAGE_KEY]: true }); } catch {}
    return { ok: true };
  }
  enabled = false;
  try { await chrome.storage.local.set({ [OVERLAY_STORAGE_KEY]: false }); } catch {}
  await unregisterVideoOverlayScript();
  return { ok: true };
}
