import {
  fetchLoginSessionViaBridge,
  submitLoginCookiesViaBridge,
} from "../src/bridge-client.js";
import { hasRecognizedLoginCookie } from "../src/site-signin-prefs.js";
import { isInLoginScope, loginCookieBases, toBridgeCookie } from "../src/login-cookie-scope.js";

let pollTimer = null;
let finished = false;

const token = location.hash.replace(/^#/, "").trim();
const titleEl = document.getElementById("title");
const descEl = document.getElementById("desc");
const openBtn = document.getElementById("open-btn");
const doneBtn = document.getElementById("done-btn");
const statusEl = document.getElementById("status");

let session = null;

function setStatus(text, isError = false) {
  statusEl.textContent = text;
  statusEl.classList.toggle("error", isError);
}

function getCookies(query) {
  return new Promise((resolve) => {
    try {
      chrome.cookies.getAll(query, (res) => resolve(res || []));
    } catch {
      resolve([]);
    }
  });
}

async function collectDomainCookies(domains, sourceUrl) {
  const all = new Map();
  const urlCookies = await getCookies({ url: sourceUrl });
  const bases = loginCookieBases(domains, sourceUrl, urlCookies);
  const lists = [urlCookies];
  for (const domain of bases) {
    lists.push(await getCookies({ domain }));
  }

  for (const list of lists) {
    for (const c of list) {
      if (!isInLoginScope(c.domain, bases)) continue;
      const key = `${c.domain}|${c.path}|${c.name}`;
      all.set(key, toBridgeCookie(c));
    }
  }
  return Array.from(all.values());
}

async function completeHandoff() {
  if (!session) return;
  doneBtn.disabled = true;
  setStatus("Reading site cookies…");
  const cookies = await collectDomainCookies(session.domains, session.url);
  if (!cookies.length) {
    setStatus("No cookies found for this site yet. Finish signing in first.", true);
    doneBtn.disabled = false;
    return;
  }
  const res = await submitLoginCookiesViaBridge({
    token,
    cookies,
    sourceUrl: session.url,
  });
  if (res.ok) {
    setStatus(`Signed in! Sent ${res.cookieCount ?? cookies.length} cookies back to OmniGet. You can close this tab.`);
    setTimeout(() => window.close(), 1800);
  } else {
    setStatus(res.message || "Could not hand cookies back to OmniGet.", true);
    doneBtn.disabled = false;
  }
}

async function boot() {
  if (!token) {
    descEl.textContent = "Missing handoff token.";
    setStatus("Start browser sign-in from OmniGet.", true);
    return;
  }
  const res = await fetchLoginSessionViaBridge(token);
  if (!res.ok || !res.session) {
    descEl.textContent = "Could not load handoff session from OmniGet.";
    setStatus(res.message || "Make sure OmniGet is running and paired.", true);
    return;
  }
  session = res.session;
  titleEl.textContent = `Sign in to ${session.site || "site"}`;
  descEl.textContent = "Sign in using your passkey or saved password in the opened tab, then click Done below to return your session to OmniGet.";
  openBtn.hidden = false;
  doneBtn.hidden = false;

  openBtn.addEventListener("click", () => {
    chrome.tabs.create({ url: session.url });
  });
  doneBtn.addEventListener("click", completeHandoff);

  chrome.tabs.create({ url: session.url });

  pollTimer = setInterval(async () => {
    if (finished || !session) return;
    const cookies = await collectDomainCookies(session.domains, session.url);
    if (hasRecognizedLoginCookie(session.url, cookies)) {
      finished = true;
      clearInterval(pollTimer);
      await completeHandoff();
    }
  }, 1500);
}

boot();
