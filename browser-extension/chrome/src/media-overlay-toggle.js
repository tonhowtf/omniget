import { getDeepSearchExcludeMatches } from "./deep-search-toggle.js";
import { hasWildcardHostPermission, requestWildcardHostPermission } from "./sniffer-toggle.js";

export const OVERLAY_STORAGE_KEY = "omniget_video_overlay_enabled";
const OVERLAY_SCRIPT_ID = "omniget-video-overlay";
const OVERLAY_SCRIPT_FILE = "src/page-media-overlay.js";

let enabled = false;

export function isVideoOverlayEnabled() {
  return enabled;
}

export async function registerVideoOverlayScript() {
  if (typeof chrome === "undefined" || !chrome.scripting?.registerContentScripts) return false;
  if (!(await hasWildcardHostPermission())) return false;
  await unregisterVideoOverlayScript();
  try {
    await chrome.scripting.registerContentScripts([
      {
        id: OVERLAY_SCRIPT_ID,
        js: [OVERLAY_SCRIPT_FILE],
        matches: ["*://*/*"],
        excludeMatches: getDeepSearchExcludeMatches(),
        runAt: "document_idle",
        allFrames: false,
        persistAcrossSessions: true,
      },
    ]);
    return true;
  } catch {
    return false;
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
    const res = await chrome.storage.local.get(OVERLAY_STORAGE_KEY);
    enabled = res?.[OVERLAY_STORAGE_KEY] === true;
  } catch {
    enabled = false;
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
