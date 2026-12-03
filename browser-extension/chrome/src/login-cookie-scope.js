function bareDomain(domain) {
  return String(domain || "").trim().replace(/^\./, "").toLowerCase();
}

function isWithin(host, base) {
  return host === base || host.endsWith(`.${base}`);
}

export function loginCookieBases(sessionDomains, sourceUrl, urlCookies) {
  const bases = new Set();
  for (const domain of sessionDomains || []) {
    const base = bareDomain(domain);
    if (base.includes(".")) bases.add(base);
  }
  let host = "";
  try {
    host = new URL(sourceUrl).hostname.toLowerCase();
  } catch {}
  if (host) {
    let widest = host;
    for (const cookie of urlCookies || []) {
      const domain = bareDomain(cookie?.domain);
      if (domain.includes(".") && isWithin(host, domain) && domain.length < widest.length) {
        widest = domain;
      }
    }
    bases.add(widest);
  }
  return [...bases];
}

export function isInLoginScope(cookieDomain, bases) {
  const domain = bareDomain(cookieDomain);
  return Boolean(domain) && bases.some((base) => isWithin(domain, base));
}

export function toBridgeCookie(cookie) {
  return {
    domain: cookie.domain,
    httpOnly: Boolean(cookie.httpOnly),
    path: cookie.path,
    secure: Boolean(cookie.secure),
    expires: cookie.expirationDate ? Math.floor(cookie.expirationDate) : 0,
    name: cookie.name,
    value: cookie.value,
    hostOnly: Boolean(cookie.hostOnly),
    sameSite: cookie.sameSite,
  };
}
