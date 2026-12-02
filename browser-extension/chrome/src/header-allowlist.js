export const ALLOWED_HEADERS = Object.freeze([
  "referer",
  "origin",
  "cookie",
  "authorization",
  "auth",
  "token",
  "key",
  "access-token",
  "api-key",
  "app-token",
  "authtoken",
  "session-id",
]);

const BLOCKED_EXACT = new Set([
  "host",
  "connection",
  "keep-alive",
  "content-length",
  "content-type",
  "accept",
  "accept-encoding",
  "accept-language",
  "user-agent",
  "range",
  "cache-control",
  "pragma",
  "dnt",
  "te",
  "trailer",
  "transfer-encoding",
  "upgrade",
  "upgrade-insecure-requests",
  "priority",
  "x-requested-with",
]);

const ALLOWED_X_HEADER =
  /(auth|token|sign|key|ticket|session|amz|goog|oss|cos|cdn|cf-|playback|media|video|client|device|app|csrf|xsrf|bili|ig-|tt-|fb-|ms-|expires|nonce|timestamp)/i;

export function isAllowedHeader(name) {
  if (typeof name !== "string") return false;
  const lower = name.trim().toLowerCase();
  if (!lower) return false;
  if (BLOCKED_EXACT.has(lower)) return false;
  if (
    lower.startsWith("sec-") ||
    lower.startsWith("proxy-") ||
    lower.startsWith("if-") ||
    lower.startsWith("x-forwarded-")
  ) {
    return false;
  }
  if (ALLOWED_HEADERS.includes(lower)) return true;
  return lower.startsWith("x-") && ALLOWED_X_HEADER.test(lower);
}

export function extractSendableHeaders(requestHeaders) {
  if (!Array.isArray(requestHeaders)) return null;
  const out = {};
  for (const header of requestHeaders) {
    if (!header || typeof header.name !== "string") continue;
    if (typeof header.value !== "string" || header.value === "") continue;
    if (!isAllowedHeader(header.name)) continue;
    out[header.name] = header.value;
  }
  return Object.keys(out).length > 0 ? out : null;
}
