import {
  fetchLoginSessionViaBridge,
  submitLoginCookiesViaBridge,
} from "../src/bridge-client.js";
import { hasRecognizedLoginCookie } from "../src/site-signin-prefs.js";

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

async function collectDomainCookies(domains, sourceUrl) {
  const all = new Map();
  const hosts = new Set(domains || []);
  try {
    const u = new URL(sourceUrl);
    hosts.add(u.hostname);
    const parts = u.hostname.split(".");
    if (parts.length >= 2) {
      hosts.add(parts.slice(-2).join("."));
    }
  } catch {}

  for (const domain of hosts) {
    const list = await new Promise((resolve) =>
      chrome.cookies.getAll({ domain }, (res) => resolve(res || []))
    );
    for (const c of list) {
      const key = `${c.domain}|${c.path}|${c.name}`;
      all.set(key, {
        name: c.name,
        value: c.value,
        domain: c.domain,
        path: c.path,
        secure: Boolean(c.secure),
        httpOnly: Boolean(c.httpOnly),
        expirationDate: c.expirationDate ?? null,
      });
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
