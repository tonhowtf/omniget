import { extractSendableHeaders } from "./header-allowlist.js";

const TTL_MS = 2 * 60 * 1000;
const MAX_ENTRIES = 256;

const byUrl = new Map();
const byOrigin = new Map();

function originOf(url) {
  try {
    const origin = new URL(url).origin;
    return origin === "null" ? "" : origin;
  } catch {
    return "";
  }
}

function isCookieName(name) {
  return name.toLowerCase() === "cookie";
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

  const origin = originOf(url);
  if (origin) {
    byOrigin.set(origin, { headers: extracted, ts: now });
    pruneMap(byOrigin, now);
  }
}

export async function resolveHeadersForUrl(url, cookieHeaderFor, now = Date.now()) {
  if (typeof url !== "string" || !url) return null;
  const exact = byUrl.get(url);
  if (exact && now - exact.ts <= TTL_MS) {
    return { ...exact.headers };
  }
  const origin = originOf(url);
  const fallback = origin ? byOrigin.get(origin) : null;
  if (!fallback || now - fallback.ts > TTL_MS) return null;

  const headers = {};
  let sawCookie = false;
  for (const [name, value] of Object.entries(fallback.headers)) {
    if (isCookieName(name)) sawCookie = true;
    else headers[name] = value;
  }
  if (sawCookie && typeof cookieHeaderFor === "function") {
    const cookie = await Promise.resolve()
      .then(() => cookieHeaderFor(url))
      .catch(() => "");
    if (cookie) headers.Cookie = cookie;
  }
  return Object.keys(headers).length > 0 ? headers : null;
}

export function clearHeaderCache() {
  byUrl.clear();
  byOrigin.clear();
}
