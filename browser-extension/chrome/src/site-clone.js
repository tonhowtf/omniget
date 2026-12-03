import { isDangerousCrawlHref } from "./site-adapters.js";

const MAX_CLONE_RESOURCES = 180;
const MAX_RESOURCE_BYTES = 12 * 1024 * 1024;
const SKIP_TRACKERS = /(google-analytics\.com|googletagmanager\.com|doubleclick\.net|facebook\.net\/.*fbevents|hotjar\.com|sentry\.io|mixpanel\.com)/i;

export function urlToRelPath(rawUrl, entryOrigin) {
  try {
    const u = new URL(rawUrl);
    let p = u.pathname || "/";
    if (p.endsWith("/")) p += "index.html";
    if (!p.includes(".") && u.origin === entryOrigin) p += ".html";
    const clean = p.replace(/^\/+/, "");
    if (u.origin === entryOrigin) {
      return clean || "index.html";
    }
    return `_ext/${u.hostname}/${clean || "resource"}`;
  } catch {
    return "index.html";
  }
}

export async function hasDebuggerPermission() {
  if (!chrome.permissions?.contains) return false;
  return new Promise((resolve) => {
    chrome.permissions.contains({ permissions: ["debugger"] }, (ok) => resolve(Boolean(ok)));
  });
}

export async function requestDebuggerPermission() {
  if (!chrome.permissions?.request) return false;
  return new Promise((resolve) => {
    chrome.permissions.request({ permissions: ["debugger"] }, (ok) => resolve(Boolean(ok)));
  });
}

function sendCdp(target, method, params = {}) {
  return new Promise((resolve, reject) => {
    chrome.debugger.sendCommand(target, method, params, (result) => {
      if (chrome.runtime.lastError) {
        reject(new Error(chrome.runtime.lastError.message));
      } else {
        resolve(result);
      }
    });
  });
}

export async function cloneTabWithDebugger(tabId, entryUrl, { settleMs = 4500 } = {}) {
  const origin = new URL(entryUrl).origin;
  const target = { tabId };
  const requests = new Map();
  const captured = [];

  await new Promise((resolve, reject) => {
    chrome.debugger.attach(target, "1.3", () => {
      if (chrome.runtime.lastError) reject(new Error(chrome.runtime.lastError.message));
      else resolve();
    });
  });

  const onEvent = (source, method, params) => {
    if (source.tabId !== tabId) return;
    if (method === "Network.responseReceived") {
      const url = params?.response?.url || "";
      if (!/^https?:\/\//i.test(url) || SKIP_TRACKERS.test(url)) return;
      if (isDangerousCrawlHref(url)) return;
      requests.set(params.requestId, {
        url,
        status: params.response.status || 200,
        contentType: params.response.mimeType || "application/octet-stream",
      });
    }
  };

  chrome.debugger.onEvent.addListener(onEvent);

  try {
    await sendCdp(target, "Network.enable");
    await sendCdp(target, "Page.reload", { ignoreCache: true });
    await new Promise((r) => setTimeout(r, settleMs));

    const entries = Array.from(requests.entries()).slice(0, MAX_CLONE_RESOURCES);
    for (const [requestId, meta] of entries) {
      try {
        const bodyRes = await sendCdp(target, "Network.getResponseBody", { requestId });
        if (!bodyRes?.body) continue;
        const b64 = bodyRes.base64Encoded
          ? bodyRes.body
          : btoa(unescape(encodeURIComponent(bodyRes.body)));
        if (b64.length * 0.75 > MAX_RESOURCE_BYTES) continue;
        captured.push({
          url: meta.url,
          rel_path: urlToRelPath(meta.url, origin),
          content_type: meta.contentType,
          status: meta.status,
          body_base64: b64,
        });
      } catch {}
    }
  } finally {
    chrome.debugger.onEvent.removeListener(onEvent);
    await new Promise((resolve) => chrome.debugger.detach(target, () => resolve()));
  }

  return captured;
}
