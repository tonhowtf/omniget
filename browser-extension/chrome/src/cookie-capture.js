import { sendCookiesViaBridge } from "./bridge-client.js";
import { isStoreExcludedHost } from "./store-policy.js";

const TRACKED_PLATFORMS = {
  "youtube.com": "youtube",
  "youtu.be": "youtube",
  "music.youtube.com": "youtube_music",
  "soundcloud.com": "soundcloud",
  "spotify.com": "spotify",
  "twitch.tv": "twitch",
  "instagram.com": "instagram",
  "x.com": "x_twitter",
  "twitter.com": "x_twitter",
  "vimeo.com": "vimeo",
  "tiktok.com": "tiktok",
  "bilibili.com": "bilibili",
  "reddit.com": "reddit",
  "pinterest.com": "pinterest",
  "bsky.app": "bluesky",
  "bsky.social": "bluesky",
  "udemy.com": "udemy",
  "hotmart.com": "hotmart",
  "hotmart.club": "hotmart",
  "courseflix.net": "courseflix",
  "kiwify.com.br": "kiwify",
  "teachable.com": "teachable",
  "thinkific.com": "thinkific",
  "kajabi.com": "kajabi",
  "coursera.org": "coursera",
  "skool.com": "skool",
};

const TWO_LABEL_PUBLIC_SUFFIXES = new Set([
  "com.br", "net.br", "org.br", "edu.br", "gov.br", "art.br", "eng.br", "app.br",
  "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk",
  "com.au", "net.au", "org.au", "edu.au",
  "co.jp", "ne.jp", "or.jp", "ac.jp",
  "com.mx", "org.mx", "com.ar", "com.co", "com.pe", "com.cl", "com.ve", "com.uy",
  "co.za", "co.nz", "co.in", "co.kr", "co.id", "com.sg", "com.hk", "com.tw", "com.my",
  "com.tr", "com.pt", "com.es", "com.pl", "com.ua", "com.ru", "com.cn", "com.ph",
]);

export function rootDomainOf(host) {
  const h = (host || "").replace(/^\./, "").toLowerCase();
  const parts = h.split(".");
  if (parts.length < 2) return h;
  const lastTwo = parts.slice(-2).join(".");
  if (parts.length >= 3 && TWO_LABEL_PUBLIC_SUFFIXES.has(lastTwo)) {
    return parts.slice(-3).join(".");
  }
  return lastTwo;
}

export function detectPlatformKind(hostname) {
  const h = (hostname || "").toLowerCase().replace(/^\./, "");
  if (h === "music.youtube.com") return "youtube_music";
  const root = rootDomainOf(h);
  return TRACKED_PLATFORMS[root] ?? "generic";
}

function chromeCookieToExtensionCookie(cookie) {
  return {
    domain: cookie.domain,
    name: cookie.name,
    value: cookie.value,
    path: cookie.path || "/",
    secure: !!cookie.secure,
    httpOnly: !!cookie.httpOnly,
    expires: cookie.expirationDate ? Math.floor(cookie.expirationDate) : 0,
    hostOnly: !!cookie.hostOnly,
    sameSite: cookie.sameSite ?? null,
  };
}

export async function captureCookiesForTab(tab, {
  cookiesApi = globalThis.chrome?.cookies,
  send = sendCookiesViaBridge,
} = {}) {
  if (!tab?.url) {
    return { ok: false, reason: "no-url" };
  }
  let parsed;
  try {
    parsed = new URL(tab.url);
  } catch {
    return { ok: false, reason: "invalid-url" };
  }
  const proto = parsed.protocol;
  if (proto !== "http:" && proto !== "https:") {
    return { ok: false, reason: "unsupported-scheme" };
  }
  if (!cookiesApi?.getAll) {
    return { ok: false, reason: "no-cookies-api" };
  }
  if (isStoreExcludedHost(parsed.hostname)) {
    return { ok: false, reason: "store-excluded" };
  }

  const root = rootDomainOf(parsed.hostname);
  const baseDetails = { domain: root };
  if (tab.cookieStoreId) baseDetails.storeId = tab.cookieStoreId;

  const queryCookies = (details) =>
    new Promise((resolve, reject) => {
      cookiesApi.getAll(details, (cookies) => {
        const err = globalThis.chrome?.runtime?.lastError;
        if (err) reject(new Error(err.message));
        else resolve(cookies || []);
      });
    });

  let raw;
  try {
    raw = await queryCookies(baseDetails);
    const topSite = `${proto}//${root}`;
    const partitioned = await queryCookies({ ...baseDetails, partitionKey: { topLevelSite: topSite } }).catch(() => []);
    if (partitioned.length > 0) {
      const seen = new Set(raw.map((c) => `${c.domain}|${c.path}|${c.name}`));
      for (const c of partitioned) {
        const key = `${c.domain}|${c.path}|${c.name}`;
        if (!seen.has(key)) {
          seen.add(key);
          raw.push(c);
        }
      }
    }
  } catch (error) {
    return { ok: false, reason: "cookies-fetch-failed", message: error?.message ?? String(error) };
  }

  if (!raw || raw.length === 0) {
    return { ok: false, reason: "no-cookies-for-domain", domain: root };
  }

  const cookies = raw.map(chromeCookieToExtensionCookie);
  const platformKind = detectPlatformKind(parsed.hostname);
  const title = (tab.title || "").trim();
  const alias = title ? `${title} (${root})` : root;

  const result = await send(cookies, {
    sourceUrl: tab.url,
    pageTitle: title || null,
    alias,
  });

  if (!result?.ok) {
    return { ok: false, reason: result?.reason ?? "send-failed", message: result?.message ?? null };
  }

  return {
    ok: true,
    domain: root,
    cookie_count: cookies.length,
    platform_kind: platformKind,
  };
}
