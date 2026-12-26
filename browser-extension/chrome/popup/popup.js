import { loadOpenAppState, isOpenAppEnabled, setOpenAppEnabled } from "../src/open-app-toggle.js";
import { dropLooseTracks, getHlsGroupKey, mainPlaylistCandidates, playlistTracks } from "../src/hls-grouping.js";
import { normalizePageKey } from "../src/sniffer-storage.js";
import { formatCookieSummary } from "../src/cookie-summary.js";
import { extractSendableHeaders } from "../src/header-allowlist.js";
import { pairTracks } from "../src/track-pairing.js";
import { estimateHlsSize } from "../src/hls-size.js";
import { formatBytes } from "../src/format-size.js";
import { isListableMedia } from "../src/media-list.js";
import { captureCookiesForTab } from "../src/cookie-capture.js";
import {
  bridgeFailureMessageKey,
  requestOneClickPair,
  subscribeQueueStream,
} from "../src/bridge-client.js";
import { isSiteSignInEnabled, setSiteSignInEnabled } from "../src/site-signin-prefs.js";
import { STORE_BUILD } from "../src/store-policy.js";
import {
  chooseInitialPopupTab,
  filterQueueItems,
  formatDeclinedBanner,
  formatQueueItemMeta,
  normalizeQueueItem,
  summarizeQueueCounts,
} from "../src/popup-helpers.js";

const APP_URL = "https://getomniget.com/download";

const tr = (k, ...subs) =>
  (chrome.i18n?.getMessage?.(k, subs.length ? subs.map(String) : undefined) || k);

const SVG = {
  play: `<svg viewBox="0 0 20 20" fill="currentColor"><path d="M6.5 4v12l10-6z"/></svg>`,
  check: `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="M4 10.5l4 4 8-8"/></svg>`,
  download: `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 3v10M6 9.5L10 13l4-3.5M4 16h12"/></svg>`,
  arrow: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M8 3v8M5 8l3 3 3-3"/></svg>`,
  warning: `<svg viewBox="0 0 20 20" fill="currentColor"><path d="M10 2L1.5 17h17L10 2zm-.75 5.5h1.5v4h-1.5v-4zm.75 6.25a.75.75 0 100-1.5.75.75 0 000 1.5z"/></svg>`,
};

let currentData = null;
const playlistTexts = new Map();
let currentActiveTab = null;
let pageTitle = "";
let pageThumbnail = "";
let activeTabName = "page";
let userPickedTab = false;
let bridgeStatus = { running: false, paired: false, endpoint: "", version: null };

let queueItems = [];
let queueOnline = false;
let queueFilter = "all";
let queueSearch = "";
let queueStreamHandle = null;
let queuePollTimer = null;
let pairAbortController = null;

let scannedImages = [];
let selectedImages = new Set();
let imageMinSize = 100;

function sendMsg(payload) {
  return new Promise((resolve) => {
    try {
      chrome.runtime.sendMessage(payload, (res) => resolve(res));
    } catch {
      resolve(null);
    }
  });
}

async function init() {
  try {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    currentActiveTab = tab ?? null;
    pageTitle = tab?.title || "";
    pageThumbnail = tab?.favIconUrl || "";
  } catch {}

  initHeaderActions();
  initTabs();
  initDownloadsControls();
  await initSettingsTab();
  initPageTools(currentActiveTab);
  initCookieCapture(currentActiveTab);
  initSiteSignInToggle(currentActiveTab);

  const [mediaRes, statusRes] = await Promise.all([
    sendMsg({ type: "getDetectedMedia" }),
    sendMsg({ type: "getBridgeStatus" }),
  ]);

  if (mediaRes) {
    currentData = mediaRes;
    const snifferToggle = document.getElementById("sniffer-toggle");
    if (snifferToggle) snifferToggle.checked = Boolean(mediaRes.snifferEnabled);
    renderContextualBanners();
    renderPageTab();
    void readMainPlaylists();
  }

  if (statusRes) {
    bridgeStatus = statusRes;
    renderBridgeStatusPill();
  }

  if (bridgeStatus.running && bridgeStatus.paired) {
    startQueueLiveFeed(true);
  } else {
    renderDownloadsTab();
  }

  chrome.runtime.onMessage.addListener((msg) => {
    if (msg?.type !== "media-detected") return;
    const currentPageKey = normalizePageKey(currentData?.tabUrl);
    if (!currentPageKey || currentPageKey !== msg.pageKey) return;
    sendMsg({ type: "getDetectedMedia" }).then((response) => {
      if (!response) return;
      currentData = response;
      renderPageTab();
      void readMainPlaylists();
    });
  });
}

function initHeaderActions() {
  const pill = document.getElementById("bridge-status-pill");
  const openAppBtn = document.getElementById("btn-open-app");
  const settingsBtn = document.getElementById("btn-open-settings");

  pill?.addEventListener("click", async () => {
    if (bridgeStatus.running && bridgeStatus.paired) return;
    if (!bridgeStatus.running) {
      await launchOmniGetFromHeader();
      return;
    }
    await runOneClickPairFromHeader();
  });

  openAppBtn?.addEventListener("click", () => {
    void sendMsg({ type: "launchOmniGet" });
  });

  settingsBtn?.addEventListener("click", () => {
    userPickedTab = true;
    switchTab(activeTabName === "settings" ? "page" : "settings");
  });
}

function renderBridgeStatusPill(customText = null) {
  const pill = document.getElementById("bridge-status-pill");
  const label = document.getElementById("bridge-status-label");
  if (!pill || !label) return;

  pill.classList.remove("connected", "pair", "offline", "muted");
  if (customText) {
    pill.classList.add("pair");
    label.textContent = customText;
    return;
  }
  if (bridgeStatus.running && bridgeStatus.paired) {
    pill.classList.add("connected");
    label.textContent = bridgeStatus.version ? `v${bridgeStatus.version}` : "Connected";
    pill.title = "Connected to OmniGet";
  } else if (bridgeStatus.running) {
    pill.classList.add("pair");
    label.textContent = "Pair in 1 click";
    pill.title = "Connect this browser to OmniGet";
  } else {
    pill.classList.add("offline");
    label.textContent = "Launch OmniGet";
    pill.title = "Start OmniGet desktop app";
  }
}

async function launchOmniGetFromHeader() {
  const pill = document.getElementById("bridge-status-pill");
  if (pill) pill.disabled = true;
  renderBridgeStatusPill("Launching…");
  const res = await sendMsg({ type: "launchOmniGet" });
  if (pill) pill.disabled = false;
  if (res?.ok) {
    const next = await sendMsg({ type: "getBridgeStatus" });
    if (next) bridgeStatus = next;
    renderBridgeStatusPill();
    if (bridgeStatus.running && bridgeStatus.paired) {
      startQueueLiveFeed(false);
    }
  } else {
    renderBridgeStatusPill();
  }
}

async function runOneClickPairFromHeader() {
  const pill = document.getElementById("bridge-status-pill");
  if (pill) pill.disabled = true;
  pairAbortController?.abort();
  pairAbortController = typeof AbortController !== "undefined" ? new AbortController() : null;
  renderBridgeStatusPill("Approve in app…");

  const result = await requestOneClickPair(bridgeStatus.endpoint, {
    signal: pairAbortController?.signal,
    onStatus: (stage) => {
      if (stage === "waiting-approval") renderBridgeStatusPill("Approve in app…");
    },
  }).catch(() => ({ ok: false }));

  if (pill) pill.disabled = false;

  if (result?.ok) {
    bridgeStatus = { ...bridgeStatus, paired: true, endpoint: result.endpoint || bridgeStatus.endpoint };
    renderBridgeStatusPill();
    startQueueLiveFeed(false);
  } else if (result?.reason === "unsupported") {
    chrome.runtime.openOptionsPage?.();
    renderBridgeStatusPill();
  } else {
    renderBridgeStatusPill();
  }
}

function renderContextualBanners() {
  const pauseBanner = document.getElementById("site-pause-banner");
  const pauseLabel = document.getElementById("site-pause-label");
  const pauseToggle = document.getElementById("site-pause-toggle");
  const tabUrl = currentData?.tabUrl || currentActiveTab?.url || "";
  const isHttp = /^https?:\/\//i.test(tabUrl);
  const host = isHttp ? getDomainFromUrl(tabUrl).replace(/^www\./, "") : "";

  if (pauseBanner && pauseLabel && pauseToggle) {
    if (currentData?.takeoverEnabled && host) {
      pauseBanner.hidden = false;
      pauseLabel.textContent = `Pause capture on ${host}`;
      pauseToggle.checked = Boolean(currentData.sitePaused);
      pauseToggle.onchange = async () => {
        const res = await sendMsg({ type: "setPausedSite", url: tabUrl, paused: pauseToggle.checked });
        if (currentData) currentData.sitePaused = Boolean(res?.paused);
      };
    } else {
      pauseBanner.hidden = true;
    }
  }

  const declinedBanner = document.getElementById("declined-banner");
  const declinedText = document.getElementById("declined-text");
  const declinedDismiss = document.getElementById("declined-dismiss");
  if (declinedBanner && declinedText && declinedDismiss) {
    const notice = formatDeclinedBanner(currentData?.lastDeclined);
    if (notice) {
      declinedBanner.hidden = false;
      declinedText.textContent = notice;
      declinedText.title = notice;
      declinedDismiss.onclick = async () => {
        declinedBanner.hidden = true;
        if (currentData) currentData.lastDeclined = null;
        await sendMsg({ type: "clearLastDeclined" });
      };
    } else {
      declinedBanner.hidden = true;
    }
  }
}

function initTabs() {
  const buttons = document.querySelectorAll(".tab-btn");
  for (const btn of buttons) {
    btn.addEventListener("click", () => {
      userPickedTab = true;
      switchTab(btn.dataset.tab || "page");
    });
  }
}

function switchTab(next) {
  activeTabName = next;
  for (const b of document.querySelectorAll(".tab-btn")) {
    const isCurrent = b.dataset.tab === next;
    b.classList.toggle("active", isCurrent);
    b.setAttribute("aria-selected", String(isCurrent));
  }
  const settingsBtn = document.getElementById("btn-open-settings");
  settingsBtn?.classList.toggle("active", next === "settings");

  document.getElementById("panel-page").hidden = next !== "page";
  document.getElementById("panel-downloads").hidden = next !== "downloads";
  document.getElementById("panel-settings").hidden = next !== "settings";

  if (next === "downloads") {
    if (!queueStreamHandle && !queuePollTimer && bridgeStatus.running && bridgeStatus.paired) {
      startQueueLiveFeed(false);
    }
    renderDownloadsTab();
  } else if (next === "page") {
    renderPageTab();
  }
}

function stopQueueLiveFeed() {
  if (queueStreamHandle) {
    queueStreamHandle.close();
    queueStreamHandle = null;
  }
  if (queuePollTimer !== null) {
    clearInterval(queuePollTimer);
    queuePollTimer = null;
  }
}

function startQueueLiveFeed(allowAutoSelectTab) {
  stopQueueLiveFeed();
  let firstSnapshot = true;

  const onSnapshot = (items) => {
    queueOnline = true;
    queueItems = Array.isArray(items) ? items : [];
    const counts = summarizeQueueCounts(queueItems);
    updateDownloadsTabBadge(counts.running);
    void sendMsg({ type: "updateQueueBadge", items: queueItems });

    if (firstSnapshot) {
      firstSnapshot = false;
      if (allowAutoSelectTab && !userPickedTab) {
        const picked = chooseInitialPopupTab({
          hasCourse: Boolean(currentData?.courseDetected),
          hasKnownPlatform: Boolean(currentData?.pageDetected?.platform),
          hasMedia: Boolean(currentData?.media?.length > 0),
          activeDownloadCount: counts.running,
        });
        if (picked !== activeTabName) switchTab(picked);
      }
    }
    if (activeTabName === "downloads") renderDownloadsTab();
  };

  const startPollingFallback = () => {
    if (queuePollTimer !== null) return;
    const poll = async () => {
      const res = await sendMsg({ type: "getBridgeQueue" });
      if (res?.ok) {
        onSnapshot(res.items);
      } else {
        queueOnline = false;
        if (activeTabName === "downloads") renderDownloadsTab();
      }
    };
    void poll();
    queuePollTimer = setInterval(poll, 1000);
  };

  queueStreamHandle = subscribeQueueStream({
    onQueue: onSnapshot,
    onError: () => {
      queueStreamHandle = null;
      startPollingFallback();
    },
  });
}

function updateDownloadsTabBadge(runningCount) {
  const badge = document.getElementById("tab-downloads-badge");
  if (!badge) return;
  if (runningCount > 0) {
    badge.hidden = false;
    badge.textContent = String(runningCount);
  } else {
    badge.hidden = true;
  }
}

window.addEventListener("unload", () => {
  stopQueueLiveFeed();
  pairAbortController?.abort();
});

function initDownloadsControls() {
  const searchInput = document.getElementById("dl-search");
  searchInput?.addEventListener("input", () => {
    queueSearch = searchInput.value || "";
    renderDownloadsTab();
  });

  for (const chip of document.querySelectorAll(".filter-chip")) {
    chip.addEventListener("click", () => {
      queueFilter = chip.dataset.filter || "all";
      for (const c of document.querySelectorAll(".filter-chip")) {
        c.classList.toggle("active", c.dataset.filter === queueFilter);
      }
      renderDownloadsTab();
    });
  }

  document.getElementById("btn-clear-completed")?.addEventListener("click", async () => {
    const done = queueItems
      .map(normalizeQueueItem)
      .filter((i) => i.statusType === "Complete");
    if (done.length === 0) return;
    await Promise.all(
      done.map((i) => sendMsg({ type: "queueAction", id: i.id, action: "remove" }))
    );
    const res = await sendMsg({ type: "getBridgeQueue" });
    if (res?.ok) {
      queueItems = res.items;
      renderDownloadsTab();
    }
  });

  document.getElementById("btn-dl-open-app")?.addEventListener("click", () => {
    void sendMsg({ type: "launchOmniGet" });
  });
}

function renderDownloadsTab() {
  const container = document.getElementById("downloads-content");
  if (!container) return;

  const counts = summarizeQueueCounts(queueItems);
  for (const key of ["all", "active", "done", "failed"]) {
    const el = document.querySelector(`.chip-count[data-count="${key}"]`);
    if (el) el.textContent = String(counts[key]);
  }
  const clearBtn = document.getElementById("btn-clear-completed");
  if (clearBtn) clearBtn.disabled = counts.done === 0;

  container.innerHTML = "";

  if (!bridgeStatus.running || !bridgeStatus.paired || (!queueOnline && queueItems.length === 0)) {
    const emptyMsg = !bridgeStatus.running
      ? tr("popup_queue_offline")
      : !bridgeStatus.paired
        ? "Pair OmniGet to view live downloads"
        : tr("popup_queue_empty");
    container.innerHTML = `
      <div class="state-empty" role="status">
        <span class="state-title">${escapeHtml(emptyMsg)}</span>
      </div>
    `;
    return;
  }

  const filtered = filterQueueItems(queueItems, { filter: queueFilter, query: queueSearch });
  if (filtered.length === 0) {
    container.innerHTML = `
      <div class="state-empty" role="status">
        <span class="state-title">${escapeHtml(queueItems.length === 0 ? tr("popup_queue_empty") : "No matching downloads")}</span>
      </div>
    `;
    return;
  }

  const list = document.createElement("div");
  list.className = "queue-list";

  for (const item of filtered.slice(0, 50)) {
    const card = document.createElement("div");
    card.className = "queue-card";
    const badgeClass =
      item.statusType === "Active" ? "active" :
      item.statusType === "Complete" ? "complete" :
      item.statusType === "Error" ? "error" : "";
    const meta = formatQueueItemMeta(item);
    const barClass = item.statusType === "Complete" ? "queue-bar-fill complete" : "queue-bar-fill";

    card.innerHTML = `
      <div class="queue-top">
        <span class="queue-title" title="${escapeHtml(item.title)}">${escapeHtml(item.title)}</span>
        <span class="queue-badge ${badgeClass}">${escapeHtml(item.statusType)}</span>
      </div>
      <div class="queue-bar"><div class="${barClass}" style="width:${item.percent}%"></div></div>
      <div class="queue-bottom">
        <span class="queue-meta" title="${escapeHtml(meta)}">${escapeHtml(meta)}</span>
        <div class="queue-actions"></div>
      </div>
    `;

    const actions = card.querySelector(".queue-actions");
    const addAction = (label, action, cls = "") => {
      const b = document.createElement("button");
      b.type = "button";
      b.className = `mini-btn ${cls}`.trim();
      b.textContent = label;
      b.addEventListener("click", async () => {
        b.disabled = true;
        await sendMsg({ type: "queueAction", id: item.id, action });
        const refreshed = await sendMsg({ type: "getBridgeQueue" });
        if (refreshed?.ok) {
          queueItems = refreshed.items;
          renderDownloadsTab();
        } else {
          b.disabled = false;
        }
      });
      actions.appendChild(b);
    };

    if (item.statusType === "Active" || item.statusType === "Queued") {
      addAction("Pause", "pause");
      addAction("Cancel", "cancel");
    } else if (item.statusType === "Paused") {
      addAction("Resume", "resume", "accent");
      addAction("Cancel", "cancel");
    } else if (item.statusType === "Complete") {
      addAction("Open", "open_file", "accent");
      addAction("Folder", "open_folder");
      addAction("Remove", "remove");
    } else if (item.statusType === "Error" || item.statusType === "Cancelled") {
      addAction("Retry", "retry", "accent");
      addAction("Remove", "remove");
    }

    list.appendChild(card);
  }

  container.appendChild(list);
}

async function initSettingsTab() {
  const takeoverToggle = document.getElementById("takeover-toggle");
  const snifferToggle = document.getElementById("sniffer-toggle");
  const overlayToggle = document.getElementById("overlay-toggle");
  const overlayFsRow = document.getElementById("overlay-fullscreen-row");
  const overlayFsToggle = document.getElementById("overlay-fullscreen-toggle");
  const deepGroup = document.getElementById("deep-search-group");
  const deepToggle = document.getElementById("deep-search-toggle");
  const openAppToggle = document.getElementById("open-app-toggle");
  const h264Group = document.getElementById("h264-group");
  const h264Toggle = document.getElementById("h264-toggle");

  let takeoverConfig = null;
  const takeoverRes = await sendMsg({ type: "getTakeoverConfig" });
  if (takeoverRes?.config) {
    takeoverConfig = takeoverRes.config;
    if (takeoverToggle) takeoverToggle.checked = Boolean(takeoverConfig.enabled);
  }
  takeoverToggle?.addEventListener("change", async () => {
    const requested = Boolean(takeoverToggle.checked);
    const next = { ...(takeoverConfig || {}), enabled: requested };
    const res = await sendMsg({ type: "saveTakeoverConfig", config: next });
    if (res?.ok && res.config) {
      takeoverConfig = res.config;
      takeoverToggle.checked = Boolean(res.config.enabled);
      if (currentData) currentData.takeoverEnabled = Boolean(res.config.enabled);
      renderContextualBanners();
    } else {
      takeoverToggle.checked = Boolean(takeoverConfig?.enabled);
    }
  });

  snifferToggle?.addEventListener("change", async () => {
    const requested = Boolean(snifferToggle.checked);
    const res = await sendMsg({ type: "toggleSniffer", enabled: requested });
    const effective = res?.enabled ?? requested;
    snifferToggle.checked = effective;
    if (currentData) {
      currentData.snifferEnabled = effective;
      renderPageTab();
    }
  });

  const overlayRes = await sendMsg({ type: "getVideoOverlay" });
  if (overlayRes) {
    if (overlayToggle) overlayToggle.checked = Boolean(overlayRes.enabled);
    if (overlayFsRow) overlayFsRow.hidden = !overlayRes.enabled;
    if (overlayFsToggle) overlayFsToggle.checked = overlayRes.hideInFullscreen !== false;
  }
  overlayToggle?.addEventListener("change", async () => {
    const requested = Boolean(overlayToggle.checked);
    const res = await sendMsg({ type: "toggleVideoOverlay", enabled: requested });
    const effective = Boolean(res?.enabled);
    overlayToggle.checked = effective;
    if (overlayFsRow) overlayFsRow.hidden = !effective;
  });
  overlayFsToggle?.addEventListener("change", async () => {
    await sendMsg({ type: "setVideoOverlayPrefs", hideInFullscreen: Boolean(overlayFsToggle.checked) });
  });

  const deepRes = await sendMsg({ type: "getDeepSearch" });
  if (deepRes?.supported && deepGroup && deepToggle) {
    deepGroup.hidden = false;
    deepToggle.checked = Boolean(deepRes.enabled);
    deepToggle.addEventListener("change", async () => {
      const requested = Boolean(deepToggle.checked);
      const res = await sendMsg({ type: "toggleDeepSearch", enabled: requested });
      deepToggle.checked = res?.enabled ?? requested;
    });
  }

  await loadOpenAppState();
  if (openAppToggle) {
    openAppToggle.checked = isOpenAppEnabled();
    openAppToggle.addEventListener("change", () => {
      setOpenAppEnabled(openAppToggle.checked);
    });
  }

  if (STORE_BUILD) {
    h264Group?.remove();
  } else {
    const h264Res = await sendMsg({ type: "getH264" });
    if (h264Res?.available === false) {
      h264Group?.remove();
    } else if (h264Res && h264Toggle) {
      h264Toggle.checked = Boolean(h264Res.enabled);
      h264Toggle.addEventListener("change", async () => {
        const res = await sendMsg({ type: "toggleH264", enabled: Boolean(h264Toggle.checked) });
        if (res && typeof res.enabled === "boolean") h264Toggle.checked = res.enabled;
      });
    }
  }

  document.getElementById("btn-advanced-options")?.addEventListener("click", () => {
    chrome.runtime.openOptionsPage?.();
  });
}

function initSiteSignInToggle(activeTab) {
  const cb = document.getElementById("site-signin-toggle");
  const row = document.getElementById("site-signin-row");
  if (!cb || !row) return;
  if (!activeTab?.url || !/^https?:\/\//i.test(activeTab.url)) {
    row.hidden = true;
    return;
  }
  isSiteSignInEnabled(activeTab.url).then((on) => {
    cb.checked = on;
  });
  cb.addEventListener("change", () => {
    setSiteSignInEnabled(activeTab.url, cb.checked);
  });
}

function initPageTools(activeTab) {
  const bind = (id, msgBuilder, busyLabel, doneLabel) => {
    const btn = document.getElementById(id);
    if (!btn) return;
    const idleLabel = btn.textContent;
    btn.addEventListener("click", async () => {
      btn.disabled = true;
      btn.textContent = busyLabel;
      const res = await sendMsg(msgBuilder());
      btn.disabled = false;
      if (res?.ok) {
        btn.classList.add("ok");
        btn.textContent = doneLabel;
      } else {
        btn.classList.add("err");
        btn.textContent = res?.reason === "permission_denied" ? "Denied" : "Failed";
      }
      setTimeout(() => {
        btn.classList.remove("ok", "err");
        btn.textContent = idleLabel;
      }, 2000);
    });
  };

  bind("btn-save-page", () => ({ type: "saveWebPage" }), "Saving…", "Saved!");
  bind("btn-clone-site", () => ({ type: "cloneSiteOffline" }), "Cloning…", "Cloned!");
  bind(
    "btn-share-ai",
    () => ({ type: "shareVideoToAi", url: activeTab?.url || "" }),
    "Preparing…",
    "Copied!"
  );
  bind(
    "btn-subtitles",
    () => ({ type: "downloadSubtitles", url: activeTab?.url || "", title: activeTab?.title || "" }),
    "Sending…",
    "Sent!"
  );

  const imgBtn = document.getElementById("btn-scan-images");
  const drawer = document.getElementById("images-drawer");
  imgBtn?.addEventListener("click", () => {
    if (!drawer) return;
    if (!drawer.hidden) {
      drawer.hidden = true;
      return;
    }
    drawer.hidden = false;
    scanAndRenderImages();
  });
}

function scanAndRenderImages() {
  const drawer = document.getElementById("images-drawer");
  if (!drawer) return;
  drawer.innerHTML = `<div class="state-empty"><div class="listening-dot"></div></div>`;
  sendMsg({ type: "scanPageImages", minSize: imageMinSize }).then((res) => {
    scannedImages = Array.isArray(res?.images) ? res.images : [];
    selectedImages = new Set(scannedImages.map((i) => i.url));
    renderImagesDrawer();
  });
}

function renderImagesDrawer() {
  const drawer = document.getElementById("images-drawer");
  if (!drawer) return;
  drawer.innerHTML = "";

  const toolbar = document.createElement("div");
  toolbar.className = "image-toolbar";
  const select = document.createElement("select");
  select.className = "image-filter";
  for (const [val, lbl] of [[0, "All sizes"], [100, "≥ 100px"], [400, "≥ 400px"], [800, "≥ 800px"]]) {
    const opt = document.createElement("option");
    opt.value = String(val);
    opt.textContent = lbl;
    opt.selected = imageMinSize === val;
    select.appendChild(opt);
  }
  select.addEventListener("change", () => {
    imageMinSize = Number(select.value) || 0;
    scanAndRenderImages();
  });

  const toggleAllBtn = document.createElement("button");
  toggleAllBtn.type = "button";
  toggleAllBtn.className = "mini-btn";
  toggleAllBtn.textContent = selectedImages.size === scannedImages.length ? "Clear" : "Select all";
  toggleAllBtn.addEventListener("click", () => {
    if (selectedImages.size === scannedImages.length) selectedImages.clear();
    else selectedImages = new Set(scannedImages.map((i) => i.url));
    renderImagesDrawer();
  });
  toolbar.append(select, toggleAllBtn);
  drawer.appendChild(toolbar);

  if (scannedImages.length === 0) {
    const empty = document.createElement("div");
    empty.className = "state-empty";
    empty.innerHTML = `<span class="state-title">${escapeHtml(tr("popup_images_empty"))}</span>`;
    drawer.appendChild(empty);
    return;
  }

  const grid = document.createElement("div");
  grid.className = "image-grid";
  for (const img of scannedImages) {
    const card = document.createElement("div");
    card.className = "image-card" + (selectedImages.has(img.url) ? " selected" : "");
    card.title = img.alt || img.url;
    const el = document.createElement("img");
    el.src = img.url;
    el.loading = "lazy";
    card.appendChild(el);
    if (img.width > 0 && img.height > 0) {
      const dim = document.createElement("span");
      dim.className = "image-dim";
      dim.textContent = `${img.width}×${img.height}`;
      card.appendChild(dim);
    }
    card.addEventListener("click", () => {
      if (selectedImages.has(img.url)) selectedImages.delete(img.url);
      else selectedImages.add(img.url);
      renderImagesDrawer();
    });
    grid.appendChild(card);
  }
  drawer.appendChild(grid);

  const footer = document.createElement("div");
  footer.className = "image-footer";
  const sendBtn = document.createElement("button");
  sendBtn.type = "button";
  sendBtn.className = "mini-btn accent";
  sendBtn.style.width = "100%";
  sendBtn.style.padding = "7px 10px";
  sendBtn.disabled = selectedImages.size === 0;
  sendBtn.textContent = tr("popup_images_send", selectedImages.size);
  sendBtn.addEventListener("click", async () => {
    if (selectedImages.size === 0) return;
    sendBtn.disabled = true;
    sendBtn.textContent = "Sending…";
    let sent = 0;
    for (const url of selectedImages) {
      const r = await sendToApp(url, "direct_file", { mediaType: "image" });
      if (r.ok) sent++;
    }
    sendBtn.textContent = tr("popup_sent_n", sent);
    setTimeout(() => window.close(), 900);
  });
  footer.appendChild(sendBtn);
  drawer.appendChild(footer);
}

function determinePageState(data) {
  if (!data) return "loading";
  if (data.pageDetected?.platform) return "known_platform";
  if (data.media?.length > 0) return "media_detected";
  if (!data.snifferEnabled) return "sniffer_off";
  return "listening";
}

function renderPageTab() {
  const content = document.getElementById("content");
  if (!content) return;
  const state = determinePageState(currentData);
  document.querySelector(".popup")?.classList.toggle("dimmed", state === "sniffer_off" && !currentData?.courseDetected);
  content.innerHTML = "";

  if (currentData?.courseDetected) {
    renderCourseCard(content, currentData.courseDetected);
  }

  if (state === "known_platform") {
    renderKnownPlatform(content);
  } else if (state === "media_detected") {
    renderMediaDetected(content);
  } else if (!currentData?.courseDetected) {
    if (state === "sniffer_off") renderSnifferOff(content);
    else renderListening(content);
  }
}

function renderCourseCard(container, course) {
  const card = document.createElement("div");
  card.className = "course-card";
  const cleanTitle = pageTitle || course.name;
  card.innerHTML = `
    <div class="course-head">
      <span class="course-badge">${escapeHtml(course.name)} Course</span>
      <span class="course-host">${escapeHtml(course.host)}</span>
    </div>
    <div class="course-title">${escapeHtml(cleanTitle)}</div>
    <button type="button" class="course-btn" id="btn-open-course">
      <span>Open Course in OmniGet</span>
    </button>
    <div class="course-hint" id="course-hint">Transfers your active ${escapeHtml(course.name)} session directly to OmniGet Courses.</div>
  `;

  const btn = card.querySelector("#btn-open-course");
  const hint = card.querySelector("#course-hint");
  btn.addEventListener("click", async () => {
    btn.disabled = true;
    hint.classList.remove("error");
    btn.textContent = "Checking access…";

    // WHY: Request origin access on demand using optional_host_permissions so install stays store-clean.
    const origins = [...new Set([
      `${course.origin}/*`,
      ...(course.domains || []).map((d) => `*://*.${d.replace(/^\./, "")}/*`),
    ])];
    try {
      if (chrome.permissions?.contains && chrome.permissions?.request) {
        const hasPerm = await chrome.permissions.contains({ origins });
        if (!hasPerm) {
          const granted = await chrome.permissions.request({ origins });
          if (!granted) {
            btn.disabled = false;
            btn.textContent = "Open Course in OmniGet";
            hint.classList.add("error");
            hint.textContent = `Access to ${course.host} is needed to share your logged-in session.`;
            return;
          }
        }
      }
    } catch {}

    btn.textContent = "Sending course & session…";
    const res = await sendMsg({
      type: "openCourseInOmniGet",
      url: currentData?.tabUrl || currentActiveTab?.url || course.url,
      title: pageTitle,
      courseId: course.id,
      domains: course.domains,
      cookieStoreId: currentData?.cookieStoreId || currentActiveTab?.cookieStoreId || null,
    });

    btn.disabled = false;
    if (res?.ok) {
      btn.classList.add("success");
      btn.textContent = res.viaWake ? "Launching OmniGet…" : "Opened in OmniGet!";
      hint.textContent = res.cookieCount > 0
        ? `Sent ${res.cookieCount} session cookies to OmniGet.`
        : "Course link sent to OmniGet.";
      setTimeout(() => window.close(), 1200);
    } else {
      btn.textContent = "Open Course in OmniGet";
      hint.classList.add("error");
      hint.textContent = tr(bridgeFailureMessageKey(res?.reason)) || res?.message || "Could not reach OmniGet";
    }
  });

  container.appendChild(card);
}

function renderKnownPlatform(container) {
  const { pageDetected, tabUrl } = currentData;
  const domain = getDomainFromUrl(tabUrl);
  const label = getDownloadLabel(pageDetected.contentType);
  const meta = domain + (pageTitle ? " · " + truncate(pageTitle, 35) : "");

  const wrap = appendPrimaryButton(container, label, meta, (btn) => {
    handleDownload(btn, tabUrl, pageDetected.platform);
  });

  const extras = document.createElement("div");
  extras.className = "primary-extras";
  const audioBtn = document.createElement("button");
  audioBtn.type = "button";
  audioBtn.className = "pill-chip";
  audioBtn.textContent = "Audio only";
  audioBtn.addEventListener("click", async () => {
    audioBtn.disabled = true;
    audioBtn.textContent = "Sending…";
    const r = await sendToApp(tabUrl, pageDetected.platform, { downloadMode: "audio" });
    audioBtn.textContent = r.ok ? "Sent!" : "Failed";
    if (r.ok) setTimeout(() => window.close(), 900);
    else setTimeout(() => { audioBtn.disabled = false; audioBtn.textContent = "Audio only"; }, 1800);
  });
  extras.appendChild(audioBtn);

  const subCount = (currentData?.subtitles || []).length;
  if (subCount > 0) {
    const subBadge = document.createElement("span");
    subBadge.className = "pill-chip accent";
    subBadge.textContent = `${subCount} subtitle${subCount === 1 ? "" : "s"}`;
    extras.appendChild(subBadge);
  }
  wrap.appendChild(extras);
}

function renderMediaDetected(container) {
  const { media } = currentData;
  const best = pickBestMedia(media);
  if (!best) {
    if (!currentData?.courseDetected) renderListening(container);
    return;
  }

  const hlsGroups = groupHlsManifests(media);
  const groups = [...hlsGroups.values()].filter((g) => g.master);
  const nonHls = media.filter((m) => m.mediaType !== "hls").filter(isListableMedia);
  const totalVideos = groups.length
    + nonHls.filter((m) => m.mediaType === "video" || m.mediaType === "dash").length;

  const domain = getDomainFromUrl(currentData.tabUrl || best.url);
  const title = pageTitle ? truncate(pageTitle, 38) : domain;
  const countText = totalVideos > 1 ? tr("popup_videos_found", totalVideos) : tr("popup_video_found_one");
  const label = best.mediaType === "audio" ? tr("popup_send_audio") : tr("popup_send_default");

  const wrap = appendPrimaryButton(container, label, `${title} · ${countText}`, (btn) => {
    handleDownload(btn, best.url, "generic", best);
  });

  const subCount = (currentData?.subtitles || []).length;
  if (subCount > 0 || best.mediaType !== "audio") {
    const extras = document.createElement("div");
    extras.className = "primary-extras";
    if (best.mediaType !== "audio") {
      const audioBtn = document.createElement("button");
      audioBtn.type = "button";
      audioBtn.className = "pill-chip";
      audioBtn.textContent = "Audio only";
      audioBtn.addEventListener("click", async () => {
        audioBtn.disabled = true;
        audioBtn.textContent = "Sending…";
        const r = await sendToApp(best.url, "generic", { ...best, downloadMode: "audio" });
        audioBtn.textContent = r.ok ? "Sent!" : "Failed";
        if (r.ok) setTimeout(() => window.close(), 900);
        else setTimeout(() => { audioBtn.disabled = false; audioBtn.textContent = "Audio only"; }, 1800);
      });
      extras.appendChild(audioBtn);
    }
    if (subCount > 0) {
      const subBadge = document.createElement("span");
      subBadge.className = "pill-chip accent";
      subBadge.textContent = `${subCount} subtitle${subCount === 1 ? "" : "s"}`;
      extras.appendChild(subBadge);
    }
    wrap.appendChild(extras);
  }

  appendMediaControls(container, media);
}

function renderListening(container) {
  container.innerHTML = `
    <div class="state-empty" role="status">
      <div class="listening-dot" aria-hidden="true"></div>
      <span class="state-title">${escapeHtml(tr("popup_listening_title"))}</span>
      <span class="state-hint">${escapeHtml(tr("popup_listening_hint"))}</span>
    </div>
  `;
}

function renderSnifferOff(container) {
  container.innerHTML = `
    <div class="state-empty" role="status">
      <span class="state-title">${escapeHtml(tr("popup_paused_title"))}</span>
      <span class="state-hint">Enable Media sniffer in Settings to detect page streams.</span>
    </div>
  `;
}

function appendPrimaryButton(container, label, meta, onClick) {
  const action = document.createElement("div");
  action.className = "primary-action";

  const btn = document.createElement("button");
  btn.className = "primary-btn";
  btn.setAttribute("aria-label", label);
  btn.innerHTML = `
    <span class="btn-icon">${SVG.play}</span>
    <div class="btn-content">
      <span class="btn-label">${escapeHtml(label)}</span>
      <span class="btn-meta">${escapeHtml(meta)}</span>
    </div>
  `;

  btn.addEventListener("click", () => onClick(btn));
  action.appendChild(btn);
  container.appendChild(action);
  return action;
}

function appendMediaControls(container, media) {
  const hlsGroups = groupHlsManifests(media);
  const groups = [...hlsGroups.values()].filter((g) => g.master);
  const nonHls = (media || []).filter((m) => m.mediaType !== "hls").filter(isListableMedia);
  const directMedia = deduplicateMedia(nonHls).slice(0, 10);
  const totalItems = groups.length + directMedia.length;

  if (groups.length >= 2) {
    const action = document.createElement("div");
    action.className = "secondary-action";

    const btn = document.createElement("button");
    btn.className = "secondary-btn";
    const sendAllLabel = tr("popup_send_all", groups.length);
    btn.setAttribute("aria-label", sendAllLabel);
    btn.innerHTML = `
      <span class="btn-icon">${SVG.download}</span>
      <div class="btn-content">
        <span class="btn-label">${escapeHtml(sendAllLabel)}</span>
      </div>
    `;

    btn.addEventListener("click", () => handleBatchDownload(btn, groups));
    action.appendChild(btn);
    container.appendChild(action);
  }

  if (totalItems > 1) {
    appendMediaList(container, groups, directMedia, totalItems);
  }
}

function appendMediaList(container, hlsGroups, directMedia, totalItems) {
  const section = document.createElement("div");
  section.className = "media-section";

  const toggleBtn = document.createElement("button");
  toggleBtn.className = "media-toggle";
  toggleBtn.setAttribute("aria-expanded", "false");
  toggleBtn.innerHTML = `
    <span>${escapeHtml(totalItems === 1 ? tr("popup_detected_one") : tr("popup_detected_many", totalItems))}</span>
    <span class="media-toggle-arrow">\u25be</span>
  `;

  const list = document.createElement("div");
  list.className = "media-list-collapsible";

  let idx = 1;
  for (const group of hlsGroups) {
    const domain = group.master.source === "deep-search"
      ? tr("popup_deep_search_badge")
      : getDomainFromUrl(group.master.url);
    const item = createMediaItem(
      tr("popup_video_n", idx),
      domain,
      () => sendToApp(group.master.url, "generic", group.master)
    );
    list.appendChild(item);
    attachHlsSizeEstimate(item, group.master, domain);
    idx++;
  }

  const { pairs, singles } = pairTracks(directMedia);

  for (const pair of pairs) {
    const name = getFilenameFromUrl(pair.video.url);
    const meta = `${tr("popup_kind_av")} · ${tr("popup_pair_files", 2)}`;
    list.appendChild(createMediaItem(name, meta, () => sendPair(pair)));
  }

  for (const entry of singles) {
    const name = getFilenameFromUrl(entry.url);
    const size = entry.sizeText || "";
    const meta = (entry.mediaType === "audio" ? tr("popup_kind_audio") : tr("popup_kind_video")) + (size ? ` · ${size}` : "");
    list.appendChild(createMediaItem(name, meta, () => sendToApp(entry.url, "generic", entry)));
  }

  const videoSingles = singles.filter((e) => e.mediaType === "video");
  const audioSingles = singles.filter((e) => e.mediaType === "audio");
  if (videoSingles.length > 0 && audioSingles.length > 0) {
    const bar = document.createElement("div");
    bar.className = "merge-bar";
    const row = document.createElement("div");
    row.className = "merge-selects";
    const vSel = document.createElement("select");
    vSel.className = "merge-select";
    videoSingles.forEach((v, i) => {
      const o = document.createElement("option");
      o.value = String(i);
      o.textContent = getFilenameFromUrl(v.url);
      vSel.appendChild(o);
    });
    const aSel = document.createElement("select");
    aSel.className = "merge-select";
    audioSingles.forEach((a, i) => {
      const o = document.createElement("option");
      o.value = String(i);
      o.textContent = getFilenameFromUrl(a.url);
      aSel.appendChild(o);
    });
    row.append(vSel, aSel);
    const mergeBtn = document.createElement("button");
    mergeBtn.type = "button";
    mergeBtn.className = "mini-btn accent";
    mergeBtn.textContent = tr("popup_merge_av");
    mergeBtn.addEventListener("click", async () => {
      mergeBtn.disabled = true;
      const v = videoSingles[Number(vSel.value)] || videoSingles[0];
      const a = audioSingles[Number(aSel.value)] || audioSingles[0];
      const res = await sendPair({ video: v, audio: a });
      if (res.ok) {
        mergeBtn.textContent = tr("popup_sent");
        setTimeout(() => window.close(), 800);
      } else {
        mergeBtn.disabled = false;
      }
    });
    bar.append(row, mergeBtn);
    list.appendChild(bar);
  }

  toggleBtn.addEventListener("click", () => {
    const expanded = list.classList.toggle("expanded");
    toggleBtn.classList.toggle("expanded", expanded);
    toggleBtn.setAttribute("aria-expanded", String(expanded));
  });

  section.appendChild(toggleBtn);
  section.appendChild(list);
  container.appendChild(section);
}

function createMediaItem(name, meta, sendFn) {
  const item = document.createElement("div");
  item.className = "media-item";
  item.innerHTML = `
    <div class="media-info">
      <div class="media-details">
        <span class="media-name">${escapeHtml(name)}</span>
        <span class="media-meta">${escapeHtml(meta)}</span>
      </div>
    </div>
    <button class="item-download-btn" aria-label="${escapeHtml(tr("popup_download_aria", name))}">${SVG.arrow}</button>
  `;

  const btn = item.querySelector(".item-download-btn");
  btn.addEventListener("click", async (e) => {
    e.stopPropagation();
    if (btn.dataset.busy) return;
    btn.dataset.busy = "1";
    const result = await sendFn();
    if (result.ok) {
      btn.innerHTML = SVG.check;
      btn.classList.add("item-success");
      setTimeout(() => window.close(), 800);
    } else {
      btn.classList.add("item-error");
      delete btn.dataset.busy;
    }
  });

  return item;
}

async function handleDownload(btn, url, platform, mediaEntry) {
  if (btn.dataset.busy) return;
  btn.dataset.busy = "1";

  btn.classList.add("sending");
  btn.querySelector(".btn-label").textContent = tr("popup_sending");
  btn.querySelector(".btn-meta").textContent = "";

  const result = await sendToApp(url, platform, mediaEntry);

  if (result.ok) {
    btn.classList.remove("sending");
    btn.classList.add("success");
    btn.querySelector(".btn-icon").innerHTML = SVG.check;
    btn.querySelector(".btn-label").textContent = result.viaWake ? "Launching OmniGet…" : tr("popup_sent");
    const summaryText = result.viaWake
      ? "Queued — flushing once OmniGet opens"
      : result.viaScheme
        ? tr("popup_sent_via_link")
        : formatCookieSummary(result.cookieSummary);
    const metaEl = btn.querySelector(".btn-meta");
    if (metaEl) metaEl.textContent = summaryText;
    setTimeout(() => window.close(), result.viaScheme ? 3000 : summaryText ? 1500 : 900);
  } else {
    showError(btn.closest(".primary-action"), result.reason);
  }
}

async function handleBatchDownload(btn, groups) {
  if (btn.dataset.busy) return;
  btn.dataset.busy = "1";

  btn.querySelector(".btn-label").textContent = tr("popup_sending_n", groups.length);
  btn.classList.add("sending");

  const result = await sendBatch(groups);

  if (result.ok) {
    btn.classList.remove("sending");
    btn.classList.add("success");
    btn.querySelector(".btn-icon").innerHTML = SVG.check;
    btn.querySelector(".btn-label").textContent = tr("popup_sent_n", result.sent);
    setTimeout(() => window.close(), 1200);
  } else if (result.sent > 0) {
    btn.classList.remove("sending");
    btn.querySelector(".btn-label").textContent = tr("popup_sent_failed", result.sent, result.failed);
    delete btn.dataset.busy;
  } else {
    showError(btn.closest(".secondary-action") || btn.parentElement);
  }
}

function showError(container, reason) {
  const message = reason === "manifest_gone"
    ? tr("popup_manifest_gone")
    : tr(bridgeFailureMessageKey(reason));
  container.innerHTML = `
    <div class="error-box">
      <div class="error-header">
        <span class="error-icon">${SVG.warning}</span>
        <span class="error-message">${escapeHtml(message)}</span>
      </div>
      <div class="error-actions">
        <button class="error-btn error-btn-primary" data-action="retry">${escapeHtml(tr("popup_try_again"))}</button>
        <button class="error-btn error-btn-secondary" data-action="open">${escapeHtml(tr("popup_get_app"))}</button>
      </div>
    </div>
  `;

  container.querySelector('[data-action="retry"]').addEventListener("click", renderPageTab);
  container.querySelector('[data-action="open"]').addEventListener("click", () => {
    chrome.tabs.create({ url: APP_URL });
  });
}

function sendToApp(url, platform, mediaEntry) {
  return new Promise((resolve) => {
    const msg = { type: "sendToOmniGet", url, platform };

    if (pageTitle) msg.title = pageTitle;
    if (pageThumbnail) msg.thumbnail = pageThumbnail;
    if (currentData?.tabUrl) msg.referer = currentData.tabUrl;
    if (mediaEntry?.mediaType) msg.mediaType = mediaEntry.mediaType;
    if (mediaEntry?.contentType) msg.contentType = mediaEntry.contentType;
    if (mediaEntry?.downloadMode) msg.downloadMode = mediaEntry.downloadMode;
    if (mediaEntry?.hasManifest) {
      msg.hasManifest = true;
      msg.tabId = mediaEntry.tabId;
      msg.frameId = mediaEntry.frameId;
    }
    msg.openApp = isOpenAppEnabled();

    const headers = extractSendableHeaders(mediaEntry?.requestHeaders);
    if (headers) msg.headers = headers;

    chrome.runtime.sendMessage(msg, (response) => {
      resolve({
        ok: response?.ok ?? false,
        reason: response?.reason ?? null,
        viaScheme: Boolean(response?.viaScheme),
        viaWake: Boolean(response?.viaWake),
        cookieSummary: response?.cookieSummary ?? null,
      });
    });
  });
}

function sendPair(pair) {
  return new Promise((resolve) => {
    const msg = {
      type: "sendToOmniGet",
      url: pair.video.url,
      platform: "generic",
      mediaType: "video",
      audioUrl: pair.audio.url,
      openApp: isOpenAppEnabled(),
    };
    if (pageTitle) msg.title = pageTitle;
    if (pageThumbnail) msg.thumbnail = pageThumbnail;
    if (currentData?.tabUrl) msg.referer = currentData.tabUrl;
    if (pair.video?.contentType) msg.contentType = pair.video.contentType;
    const vHeaders = extractSendableHeaders(pair.video?.requestHeaders);
    if (vHeaders) msg.headers = vHeaders;
    const aHeaders = extractSendableHeaders(pair.audio?.requestHeaders);
    if (aHeaders) msg.audioHeaders = aHeaders;
    chrome.runtime.sendMessage(msg, (response) => {
      resolve({
        ok: response?.ok ?? false,
        reason: response?.reason ?? null,
        cookieSummary: response?.cookieSummary ?? null,
      });
    });
  });
}

function attachHlsSizeEstimate(item, master, fallbackMeta) {
  if (master.sizeText) return;
  const metaEl = item.querySelector(".media-meta");
  if (!metaEl) return;

  estimateHlsSize(master.url, { referer: currentData?.tabUrl || "" })
    .then((bytes) => {
      const size = formatBytes(bytes);
      if (!size || !metaEl.isConnected) return;
      metaEl.textContent = `${fallbackMeta} · ${tr("popup_size_approx", size)}`;
    })
    .catch(() => {});
}

async function sendBatch(groups) {
  let sent = 0;
  let failed = 0;

  for (const group of groups) {
    if (!group.master) continue;
    const res = await sendToApp(group.master.url, "generic", group.master);
    if (res.ok) sent++;
    else failed++;
    await new Promise((r) => setTimeout(r, 200));
  }

  return { sent, failed, ok: failed === 0 };
}

async function readMainPlaylists() {
  const hls = (currentData?.media || []).filter((m) => m.mediaType === "hls");
  if (hls.length < 2) return;
  const unread = mainPlaylistCandidates(hls).filter((m) => !playlistTexts.has(m.url)).slice(0, 6);
  const read = await Promise.all(unread.map(async (m) => {
    try {
      const response = await fetch(m.url, { signal: AbortSignal.timeout(4000) });
      const text = response.ok ? await response.text() : "";
      playlistTexts.set(m.url, text);
      return playlistTracks(text, m.url).length > 0;
    } catch {
      playlistTexts.set(m.url, "");
      return false;
    }
  }));
  if (read.some(Boolean)) renderPageTab();
}

function groupHlsManifests(media) {
  const hlsItems = dropLooseTracks((media || []).filter((m) => m.mediaType === "hls"), playlistTexts);
  const groups = new Map();

  for (const item of hlsItems) {
    const filename = getFilenameFromUrl(item.url).toLowerCase();
    if (filename.includes("subtitle") || filename.includes("caption")) continue;

    const key = getHlsGroupKey(item.url);
    if (!groups.has(key)) groups.set(key, { master: null, variants: [], all: [] });

    const group = groups.get(key);
    group.all.push(item);

    if (filename.includes("master") || filename.includes("playlist") || filename === "index.m3u8") {
      group.master = item;
    } else if (!group.master) {
      group.master = item;
    }
  }

  return groups;
}

function pickBestMedia(media) {
  if (!media || media.length === 0) return null;

  const hlsGroups = groupHlsManifests(media);
  if (hlsGroups.size > 0) {
    let bestGroup = null;
    let latestTime = 0;

    for (const [, group] of hlsGroups) {
      if (!group.master) continue;
      const maxTime = Math.max(...group.all.map((m) => m.detectedAt));
      if (maxTime > latestTime) {
        latestTime = maxTime;
        bestGroup = group;
      }
    }

    if (bestGroup?.master) return bestGroup.master;
  }

  const videoItems = media.filter((m) => m.mediaType === "video" && isListableMedia(m));
  if (videoItems.length > 0) {
    return videoItems.reduce((best, m) => (m.contentLength > best.contentLength ? m : best), videoItems[0]);
  }

  const dashItems = media.filter((m) => m.mediaType === "dash");
  if (dashItems.length > 0) {
    return dashItems.reduce((best, m) => (m.detectedAt > best.detectedAt ? m : best), dashItems[0]);
  }

  return null;
}

function getDownloadLabel(contentType) {
  switch (contentType) {
    case "playlist": return tr("popup_lbl_playlist");
    case "video": return tr("popup_lbl_video");
    case "reel": return tr("popup_lbl_reel");
    case "post": return tr("popup_lbl_post");
    case "short": return tr("popup_lbl_short");
    case "clip": return tr("popup_lbl_clip");
    case "image": return tr("popup_lbl_image");
    case "audio": return tr("popup_lbl_audio");
    case "profile": return tr("popup_lbl_profile");
    default: return tr("popup_lbl_page");
  }
}

const RANGE_QUERY_KEYS = new Set(["range", "bytestart", "byteend", "rn", "rbuf", "alr"]);

function canonicalMediaKey(url, mediaType) {
  try {
    const u = new URL(url);
    const kept = [];
    for (const [k, v] of u.searchParams.entries()) {
      if (!RANGE_QUERY_KEYS.has(k.toLowerCase())) kept.push(`${k}=${v}`);
    }
    kept.sort();
    return `${u.hostname}${u.pathname}?${kept.join("&")}#${mediaType || ""}`;
  } catch {
    return `${url}#${mediaType || ""}`;
  }
}

function deduplicateMedia(media) {
  const seen = new Map();
  for (const m of media) {
    const key = canonicalMediaKey(m.url, m.mediaType);
    const existing = seen.get(key);
    if (!existing || (m.contentLength || 0) > (existing.contentLength || 0)) {
      seen.set(key, m);
    }
  }
  return [...seen.values()].sort((a, b) => (b.contentLength || 0) - (a.contentLength || 0));
}

function getDomainFromUrl(url) {
  try { return new URL(url).hostname; } catch { return ""; }
}

function getFilenameFromUrl(url) {
  try {
    const path = new URL(url).pathname;
    const parts = path.split("/");
    const last = parts[parts.length - 1];
    if (last && last.includes(".")) return decodeURIComponent(last).substring(0, 50);
    return `${url.substring(0, 60)}…`;
  } catch {
    return `${String(url || "").substring(0, 60)}…`;
  }
}

function truncate(str, max) {
  return str.length > max ? `${str.substring(0, max)}…` : str;
}

function escapeHtml(str) {
  return String(str ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function initCookieCapture(activeTab) {
  const wrap = document.getElementById("cookie-capture");
  const btn = document.getElementById("cookie-capture-btn");
  const label = document.getElementById("cookie-capture-label");
  if (!wrap || !btn || !label) return;

  const url = activeTab?.url ?? "";
  let isHttpish = false;
  try {
    const p = new URL(url);
    isHttpish = p.protocol === "http:" || p.protocol === "https:";
  } catch {}

  if (!isHttpish) {
    wrap.hidden = true;
    return;
  }

  let busy = false;
  btn.addEventListener("click", async () => {
    if (busy) return;
    busy = true;
    btn.disabled = true;
    btn.removeAttribute("data-state");
    label.textContent = "Syncing…";

    const result = await captureCookiesForTab(activeTab);
    busy = false;
    btn.disabled = false;

    if (result.ok) {
      btn.dataset.state = "success";
      label.textContent = `Saved ${result.cookie_count}`;
      setTimeout(() => {
        btn.removeAttribute("data-state");
        label.textContent = "Sync cookies";
      }, 3000);
    } else {
      btn.dataset.state = "error";
      label.textContent = explainFailure(result);
      setTimeout(() => {
        btn.removeAttribute("data-state");
        label.textContent = "Sync cookies";
      }, 3500);
    }
  });
}

function explainFailure(result) {
  switch (result?.reason) {
    case "no-url": return tr("popup_ckerr_no_url");
    case "invalid-url": return tr("popup_ckerr_invalid_url");
    case "unsupported-scheme": return tr("popup_ckerr_unsupported");
    case "no-cookies-api": return tr("popup_ckerr_no_api");
    case "no-cookies-for-domain": return tr("popup_ckerr_no_cookies");
    case "missing-token": return tr("popup_ckerr_missing_token");
    case "missing-endpoint": return tr("popup_ckerr_missing_endpoint");
    case "fetch-failed": return tr("popup_ckerr_fetch_failed");
    case "unauthorized": return tr("popup_ckerr_unauthorized");
    default: return tr("popup_ckerr_default");
  }
}

init();
