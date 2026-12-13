import { isStoreExcludedHost } from "./store-policy.js";

export const DEFAULT_PLATFORM_COOKIE_DOMAINS = Object.freeze({
  youtube: [".youtube.com", ".google.com"],
  instagram: [".instagram.com", ".cdninstagram.com", ".fbcdn.net"],
  tiktok: [".tiktok.com", ".tiktokcdn.com"],
  twitter: [".twitter.com", ".x.com"],
  reddit: [".reddit.com"],
  twitch: [".twitch.tv", ".jtvnw.net"],
  vimeo: [".vimeo.com", ".vimeocdn.com"],
  bilibili: [".bilibili.com", ".bilivideo.com"],
  soundcloud: [".soundcloud.com", ".sndcdn.com"],
  pinterest: [".pinterest.com"],
  bluesky: [".bsky.app", ".bsky.social"],
  telegram: [".telegram.org", ".t.me"],
  udemy: [".udemy.com", ".udemycdn.com"],
  hotmart: [".hotmart.com", ".hotmart.club"],
  courseflix: [".courseflix.net"],
  kiwify: [".kiwify.com.br", ".kiwify.com"],
  eduzz: [".eduzz.com", ".nutror.com"],
  memberkit: [".memberkit.com.br"],
  teachable: [".teachable.com"],
  thinkific: [".thinkific.com"],
  kajabi: [".kajabi.com", ".mykajabi.com"],
  coursera: [".coursera.org"],
  pandavideo: [".pandavideo.com.br"],
  bunny: [".bunnycdn.com", ".mediadelivery.net"],
  wistia: [".wistia.com", ".wistia.net"],
  loom: [".loom.com"],
  cloudflarestream: [".cloudflarestream.com"],
  gumroad: [".gumroad.com"],
  patreon: [".patreon.com"],
  podia: [".podia.com"],
  skool: [".skool.com"],
  rocketseat: [".rocketseat.com.br"],
});

export const COOKIE_DOMAINS_RESOURCE_PATH = "src/cookies-domains.json";

const TWO_LABEL_PUBLIC_SUFFIXES = new Set([
  "com.br", "net.br", "org.br", "edu.br", "gov.br", "art.br", "eng.br", "app.br",
  "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk",
  "com.au", "net.au", "org.au", "edu.au",
  "co.jp", "ne.jp", "or.jp", "ac.jp",
  "com.mx", "org.mx", "com.ar", "com.co", "com.pe", "com.cl", "com.ve", "com.uy",
  "co.za", "co.nz", "co.in", "co.kr", "co.id", "com.sg", "com.hk", "com.tw", "com.my",
  "com.tr", "com.pt", "com.es", "com.pl", "com.ua", "com.ru", "com.cn", "com.ph",
]);

let cachedDomains = null;
let cacheSource = null;

export async function loadPlatformCookieDomains() {
  if (cachedDomains) return cachedDomains;
  const loaded = await fetchCookieDomainsFromResource();
  if (loaded) {
    cachedDomains = Object.freeze(loaded);
    cacheSource = "resource";
    return cachedDomains;
  }
  cachedDomains = DEFAULT_PLATFORM_COOKIE_DOMAINS;
  cacheSource = "default";
  return cachedDomains;
}

export function getPlatformCookieDomainsCacheSource() {
  return cacheSource;
}

export function resetPlatformCookieDomainsCacheForTesting() {
  cachedDomains = null;
  cacheSource = null;
}

async function fetchCookieDomainsFromResource() {
  if (
    typeof chrome === "undefined" ||
    !chrome.runtime ||
    typeof chrome.runtime.getURL !== "function" ||
    typeof fetch !== "function"
  ) {
    return null;
  }
  try {
    const url = chrome.runtime.getURL(COOKIE_DOMAINS_RESOURCE_PATH);
    const response = await fetch(url);
    if (!response.ok) return null;
    const parsed = await response.json();
    return isValidDomainsMap(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

function isValidDomainsMap(value) {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  for (const key of Object.keys(value)) {
    const entry = value[key];
    if (!Array.isArray(entry)) return false;
    if (!entry.every((d) => typeof d === "string" && d.length > 0)) return false;
  }
  return true;
}

export function normalizeCookieEntry(c) {
  return {
    domain: c.domain,
    httpOnly: Boolean(c.httpOnly),
    path: c.path || "/",
    secure: Boolean(c.secure),
    expires: c.expirationDate ? Math.floor(c.expirationDate) : (typeof c.expires === "number" ? Math.floor(c.expires) : 0),
    name: c.name,
    value: c.value ?? "",
    hostOnly: c.hostOnly,
    sameSite: c.sameSite,
  };
}

function registrableDomainOf(host) {
  const clean = String(host || "").replace(/^\./, "").toLowerCase();
  const parts = clean.split(".").filter(Boolean);
  if (parts.length < 2) return clean;
  const lastTwo = parts.slice(-2).join(".");
  if (parts.length >= 3 && TWO_LABEL_PUBLIC_SUFFIXES.has(lastTwo)) {
    return parts.slice(-3).join(".");
  }
  return lastTwo;
}

export function topLevelSiteOf(rawUrl) {
  if (typeof rawUrl !== "string" || !rawUrl) return "";
  try {
    const u = new URL(rawUrl);
    if (u.protocol !== "http:" && u.protocol !== "https:") return "";
    const site = registrableDomainOf(u.hostname);
    return site ? `${u.protocol}//${site}` : "";
  } catch {
    return "";
  }
}

export function parseCookieHeader(rawHeader, rawUrl) {
  if (typeof rawHeader !== "string" || !rawHeader.trim()) return [];
  let host = "";
  let secure = true;
  try {
    const u = new URL(rawUrl);
    host = u.hostname.toLowerCase();
    secure = u.protocol === "https:";
  } catch {
    return [];
  }
  if (!host) return [];

  const out = [];
  for (const segment of rawHeader.split(";")) {
    const idx = segment.indexOf("=");
    if (idx <= 0) continue;
    const name = segment.slice(0, idx).trim();
    const value = segment.slice(idx + 1).trim();
    if (!name) continue;
    out.push({
      domain: host,
      httpOnly: false,
      path: "/",
      secure,
      expires: 0,
      name,
      value,
      hostOnly: true,
      sameSite: null,
    });
  }
  return out;
}

async function safeGetAll(getAllCookies, details) {
  try {
    const list = await getAllCookies(details);
    return Array.isArray(list) ? list : [];
  } catch {
    return [];
  }
}

export async function collectCookiesForTransfer({
  urls = [],
  domains = [],
  topLevelUrl = "",
  storeId = null,
  sentCookieHeader = "",
  sentCookieUrl = "",
  getAllCookies = defaultGetAllCookies,
} = {}) {
  const dedup = new Map();
  const addCookie = (raw, preferOverEmpty = true) => {
    if (!raw || typeof raw.name !== "string" || !raw.name) return;
    if (!raw.domain || isStoreExcludedHost(raw.domain)) return;
    const normalized = normalizeCookieEntry(raw);
    const key = `${normalized.domain.toLowerCase()}|${normalized.path}|${normalized.name}`;
    const existing = dedup.get(key);
    if (!existing) {
      dedup.set(key, normalized);
    } else if (preferOverEmpty && !existing.value && normalized.value) {
      dedup.set(key, normalized);
    }
  };

  const uniqueUrls = [];
  const seenUrls = new Set();
  for (const candidate of urls) {
    if (typeof candidate !== "string" || !/^https?:\/\//i.test(candidate)) continue;
    if (seenUrls.has(candidate)) continue;
    seenUrls.add(candidate);
    uniqueUrls.push(candidate);
  }

  const baseFilter = storeId ? { storeId } : {};
  const topSite = topLevelSiteOf(topLevelUrl || uniqueUrls[uniqueUrls.length - 1] || uniqueUrls[0] || "");

  for (const url of uniqueUrls) {
    const direct = await safeGetAll(getAllCookies, { url, ...baseFilter });
    for (const c of direct) addCookie(c);

    // WHY: Query CHIPS partitioned cookies (used by embedded LMS players and third-party CDNs) with graceful fallback.
    if (topSite) {
      const partitioned = await safeGetAll(getAllCookies, {
        url,
        partitionKey: { topLevelSite: topSite },
        ...baseFilter,
      });
      for (const c of partitioned) addCookie(c);
    }
    const crossSitePartitioned = await safeGetAll(getAllCookies, {
      url,
      partitionKey: {},
      ...baseFilter,
    });
    for (const c of crossSitePartitioned) addCookie(c);
  }

  const seenDomains = new Set();
  for (const domain of domains) {
    const clean = typeof domain === "string" ? domain.trim().toLowerCase() : "";
    if (!clean || seenDomains.has(clean)) continue;
    seenDomains.add(clean);
    const list = await safeGetAll(getAllCookies, { domain: clean, ...baseFilter });
    for (const c of list) addCookie(c);
    if (topSite) {
      const partList = await safeGetAll(getAllCookies, {
        domain: clean,
        partitionKey: { topLevelSite: topSite },
        ...baseFilter,
      });
      for (const c of partList) addCookie(c);
    }
  }

  if (sentCookieHeader) {
    const targetUrl = sentCookieUrl || uniqueUrls[0] || "";
    const parsed = parseCookieHeader(sentCookieHeader, targetUrl);
    for (const item of parsed) {
      // WHY: Keep full cookies.getAll metadata (httpOnly/expires) when already present; fill missing/partitioned cookies from onSendHeaders.
      const alreadyHasName = [...dedup.values()].some(
        (existing) => existing.name === item.name && Boolean(existing.value)
      );
      if (!alreadyHasName) {
        addCookie(item, true);
      }
    }
  }

  return [...dedup.values()];
}

export async function extractCookiesForPlatform(
  platform,
  getAllCookies = defaultGetAllCookies,
  domainsOverride = null,
  { storeId = null, topLevelUrl = "" } = {}
) {
  const byPlatform = domainsOverride || (await loadPlatformCookieDomains());
  const domains = byPlatform[platform];
  if (!domains) return null;

  const baseFilter = storeId ? { storeId } : {};
  const topSite = topLevelUrl ? topLevelSiteOf(topLevelUrl) : "";
  const seen = new Map();
  const ordered = [];

  for (const domain of domains) {
    const cookies = await safeGetAll(getAllCookies, { domain, ...baseFilter });
    for (const c of cookies) {
      const normalized = normalizeCookieEntry(c);
      const key = `${normalized.domain}|${normalized.path}|${normalized.name}`;
      if (!seen.has(key)) {
        seen.set(key, normalized);
        ordered.push(normalized);
      }
    }
    if (topSite) {
      const part = await safeGetAll(getAllCookies, {
        domain,
        partitionKey: { topLevelSite: topSite },
        ...baseFilter,
      });
      for (const c of part) {
        const normalized = normalizeCookieEntry(c);
        const key = `${normalized.domain}|${normalized.path}|${normalized.name}`;
        if (!seen.has(key)) {
          seen.set(key, normalized);
          ordered.push(normalized);
        }
      }
    }
  }

  if (ordered.length === 0) return null;
  return ordered;
}

function defaultGetAllCookies(details) {
  if (typeof chrome === "undefined" || !chrome.cookies?.getAll) {
    return Promise.resolve([]);
  }
  return chrome.cookies.getAll(details);
}
