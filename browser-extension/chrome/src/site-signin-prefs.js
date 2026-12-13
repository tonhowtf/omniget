const STORAGE_KEY = "omniget_site_signin_prefs";

export const RECOGNIZED_AUTH_COOKIES = Object.freeze({
  "bilibili.com": ["SESSDATA"],
  "youtube.com": ["SAPISID", "__Secure-3PSID", "LOGIN_INFO"],
  "x.com": ["auth_token"],
  "twitter.com": ["auth_token"],
  "instagram.com": ["sessionid"],
  "tiktok.com": ["sessionid", "sid_tt"],
  "reddit.com": ["reddit_session", "token_v2"],
  "douyin.com": ["sessionid", "passport_csrf_token"],
  "xiaohongshu.com": ["web_session"],
  "udemy.com": ["access_token", "dj_session_id", "client_id"],
  "courseflix.net": ["token", "session"],
  "hotmart.com": ["hmVlcIntegration", "HOTMART_SSO", "JSESSIONID", "hotmart_session"],
  "hotmart.club": ["hmVlcIntegration", "HOTMART_SSO"],
  "kiwify.com.br": ["access_token", "token", "kiwify_session"],
  "teachable.com": ["_fedora_session", "user_session_id"],
  "kajabi.com": ["_kjb_session"],
  "coursera.org": ["CAUTH"],
  "skool.com": ["auth_token", "client_id"],
});

export function normalizeHost(rawUrlOrHost) {
  if (!rawUrlOrHost) return "";
  try {
    const h = rawUrlOrHost.includes("://") ? new URL(rawUrlOrHost).hostname : rawUrlOrHost;
    return h.toLowerCase().replace(/^www\./, "");
  } catch {
    return String(rawUrlOrHost).toLowerCase().replace(/^www\./, "");
  }
}

export function hasRecognizedLoginCookie(urlOrHost, cookies) {
  const host = normalizeHost(urlOrHost);
  if (!host || !Array.isArray(cookies)) return false;
  for (const [domain, names] of Object.entries(RECOGNIZED_AUTH_COOKIES)) {
    if (host === domain || host.endsWith(`.${domain}`)) {
      return cookies.some((c) => names.includes(c.name) && Boolean(c.value));
    }
  }
  return false;
}

export async function isSiteSignInEnabled(urlOrHost, { storage = globalThis.chrome?.storage?.local } = {}) {
  const host = normalizeHost(urlOrHost);
  if (!host || !storage?.get) return true;
  return new Promise((resolve) => {
    storage.get([STORAGE_KEY], (items) => {
      const map = items?.[STORAGE_KEY] || {};
      resolve(map[host] !== false);
    });
  });
}

export async function setSiteSignInEnabled(urlOrHost, enabled, { storage = globalThis.chrome?.storage?.local } = {}) {
  const host = normalizeHost(urlOrHost);
  if (!host || !storage?.get || !storage?.set) return Boolean(enabled);
  return new Promise((resolve) => {
    storage.get([STORAGE_KEY], (items) => {
      const map = { ...(items?.[STORAGE_KEY] || {}), [host]: Boolean(enabled) };
      storage.set({ [STORAGE_KEY]: map }, () => resolve(Boolean(enabled)));
    });
  });
}
