import { extractSendableHeaders } from "./header-allowlist.js";

const TTL_MS = 2 * 60 * 1000;
const MAX_ENTRIES = 256;

const byUrl = new Map();
const byHost = new Map();

function hostOf(url) {
  try {
    return new URL(url).hostname.toLowerCase();
  } catch {
    return "";
  }
}

function pruneMap(map, now) {
  for (const [key, entry] of map.entries()) {
    if (now - entry.ts > TTL_MS) {
      map.delete(key);
    }
  }
  while (map.size > MAX_ENTRIES) {
    const oldest = map.keys().next().value;
    if (oldest === undefined) break;
    map.delete(oldest);
  }
}

export function mergeSetCookies(existingCookie, responseHeaders) {
  if (!Array.isArray(responseHeaders) || responseHeaders.length === 0) {
    return existingCookie || "";
  }
  const map = new Map();
  if (typeof existingCookie === "string" && existingCookie.trim()) {
    for (const part of existingCookie.split(";")) {
      const idx = part.indexOf("=");
      if (idx <= 0) continue;
      map.set(part.slice(0, idx).trim(), part.slice(idx + 1).trim());
    }
  }
  for (const h of responseHeaders) {
    if (!h || typeof h.name !== "string" || h.name.toLowerCase() !== "set-cookie") continue;
    const raw = typeof h.value === "string" ? h.value : "";
    const firstPair = raw.split(";")[0];
    const idx = firstPair.indexOf("=");
    if (idx <= 0) continue;
    const name = firstPair.slice(0, idx).trim();
    const val = firstPair.slice(idx + 1).trim();
    if (name) map.set(name, val);
  }
  if (map.size === 0) return "";
  return [...map.entries()].map(([k, v]) => `${k}=${v}`).join("; ");
}

export function recordRequestHeaders(url, requestHeaders, responseHeaders = null, now = Date.now()) {
  if (typeof url !== "string" || !url) return;
  const extracted = extractSendableHeaders(requestHeaders) || {};
  if (Array.isArray(responseHeaders)) {
    const existingCookieKey = Object.keys(extracted).find((k) => k.toLowerCase() === "cookie");
    const merged = mergeSetCookies(existingCookieKey ? extracted[existingCookieKey] : "", responseHeaders);
    if (merged) {
      extracted[existingCookieKey || "Cookie"] = merged;
    }
  }
  if (Object.keys(extracted).length === 0) return;

  byUrl.set(url, { headers: extracted, ts: now });
  pruneMap(byUrl, now);

  const host = hostOf(url);
  if (host) {
    byHost.set(host, { headers: extracted, ts: now });
    pruneMap(byHost, now);
  }
}

export function lookupHeadersForUrl(url, now = Date.now()) {
  if (typeof url !== "string" || !url) return null;
  const exact = byUrl.get(url);
  if (exact && now - exact.ts <= TTL_MS) {
    return { ...exact.headers };
  }
  const host = hostOf(url);
  if (host) {
    const fallback = byHost.get(host);
    if (fallback && now - fallback.ts <= TTL_MS) {
      return { ...fallback.headers };
    }
  }
  return null;
}

export function clearHeaderCache() {
  byUrl.clear();
  byHost.clear();
}
