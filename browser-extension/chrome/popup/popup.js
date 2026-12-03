import { loadOpenAppState, isOpenAppEnabled, setOpenAppEnabled } from "../src/open-app-toggle.js";
import { getHlsGroupKey } from "../src/hls-grouping.js";
import { normalizePageKey } from "../src/sniffer-storage.js";
import { formatCookieSummary } from "../src/cookie-summary.js";
import { extractSendableHeaders } from "../src/header-allowlist.js";
import { pairTracks } from "../src/track-pairing.js";
import { estimateHlsSize } from "../src/hls-size.js";
import { formatBytes } from "../src/format-size.js";
import { isListableMedia } from "../src/media-list.js";
import { captureCookiesForTab } from "../src/cookie-capture.js";
import { bridgeFailureMessageKey } from "../src/bridge-client.js";
import { isSiteSignInEnabled, setSiteSignInEnabled } from "../src/site-signin-prefs.js";

const APP_URL = "https://getomniget.com/download";

const tr = (k, ...subs) =>
  (chrome.i18n?.getMessage?.(k, subs.length ? subs.map(String) : undefined) || k);

const SVG = {
  play: `<svg viewBox="0 0 20 20" fill="currentColor"><path d="M6.5 4v12l10-6z"/></svg>`,
  check: `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path class="checkmark-path" d="M4 10.5l4 4 8-8"/></svg>`,
  checkStatic: `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="M4 10.5l4 4 8-8"/></svg>`,
  download: `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 3v10M6 9.5L10 13l4-3.5M4 16h12"/></svg>`,
  arrow: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M8 3v8M5 8l3 3 3-3"/></svg>`,
  warning: `<svg viewBox="0 0 20 20" fill="currentColor"><path d="M10 2L1.5 17h17L10 2zm-.75 5.5h1.5v4h-1.5v-4zm.75 6.25a.75.75 0 100-1.5.75.75 0 000 1.5z"/></svg>`,
};

let currentData = null;
let pageTitle = "";
let pageThumbnail = "";
let activeTabName = "page";
let queuePollTimer = null;
let scannedImages = [];
let selectedImages = new Set();
let imageMinSize = 100;
let imageTabUrl = "";

function localizeStatic() {
  const openApp = tr("popup_open_app_label");
  const sniffer = tr("popup_sniffer_label");
  const h264 = tr("popup_h264_label");
  const h264Wrap = document.getElementById("h264-toggle")?.closest(".toggle-group");
  if (h264Wrap && h264) h264Wrap.title = h264;
  if (h264) document.getElementById("h264-toggle")?.setAttribute("aria-label", h264);
  const openWrap = document.getElementById("open-app-toggle")?.closest(".toggle-group");
  if (openWrap) openWrap.title = openApp;
  document.getElementById("open-app-toggle")?.setAttribute("aria-label", openApp);
  const snifWrap = document.getElementById("sniffer-toggle")?.closest(".toggle-group");
  if (snifWrap) snifWrap.title = sniffer;
  document.getElementById("sniffer-toggle")?.setAttribute("aria-label", sniffer);
  const deep = tr("popup_deep_search_label");
  const deepWrap = document.getElementById("deep-search-group");
  if (deepWrap && deep) deepWrap.title = deep;
  if (deep) document.getElementById("deep-search-toggle")?.setAttribute("aria-label", deep);
  const ckLabel = document.getElementById("cookie-capture-label");
  if (ckLabel) ckLabel.textContent = tr("popup_ck_btn");
  const ckHint = document.getElementById("cookie-capture-hint");
  if (ckHint) ckHint.textContent = tr("popup_ck_hint");
  const tabPage = document.getElementById("tab-page");
  if (tabPage) tabPage.textContent = tr("popup_tab_page");
  const tabDownloads = document.getElementById("tab-downloads");
  if (tabDownloads) tabDownloads.textContent = tr("popup_tab_downloads");
  const tabImages = document.getElementById("tab-images");
  if (tabImages) tabImages.textContent = tr("popup_tab_images");
}

async function init() {
  localizeStatic();
  const toggle = document.getElementById("sniffer-toggle");
  const openAppToggle = document.getElementById("open-app-toggle");

  let activeTab = null;
  try {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    activeTab = tab ?? null;
    pageTitle = tab?.title || "";
    pageThumbnail = tab?.favIconUrl || "";
  } catch {}

  initCookieCapture(activeTab);

  const h264Toggle = document.getElementById("h264-toggle");
  chrome.runtime.sendMessage({ type: "getH264" }, (r) => {
    if (r?.available === false) { h264Toggle?.closest(".toggle-group")?.remove(); return; }
    if (r && h264Toggle) h264Toggle.checked = r.enabled;
  });
  h264Toggle?.addEventListener("change", () => {
    chrome.runtime.sendMessage({ type: "toggleH264", enabled: h264Toggle.checked }, (r) => { if (r && h264Toggle.checked !== r.enabled) h264Toggle.checked = r.enabled; });
  });

  await loadOpenAppState();
  openAppToggle.checked = isOpenAppEnabled();
  openAppToggle.addEventListener("change", () => {
    setOpenAppEnabled(openAppToggle.checked);
  });

  initDeepSearchToggle();
  initQuickActions(activeTab);
  initSiteSignInToggle(activeTab);
  initTabs();

  chrome.runtime.sendMessage({ type: "getDetectedMedia" }, (response) => {
    if (!response) return;
    currentData = response;
    toggle.checked = response.snifferEnabled;
    render();
  });

  toggle.addEventListener("change", () => {
    const requested = toggle.checked;
    chrome.runtime.sendMessage({ type: "toggleSniffer", enabled: requested }, (response) => {
      const effective = response?.enabled ?? requested;
      if (toggle.checked !== effective) toggle.checked = effective;
      if (currentData) {
        currentData.snifferEnabled = effective;
        render();
      }
    });
    if (currentData) {
      currentData.snifferEnabled = requested;
      render();
    }
  });

  chrome.runtime.onMessage.addListener((msg) => {
    if (msg?.type !== "media-detected") return;
    const currentPageKey = normalizePageKey(currentData?.tabUrl);
    if (!currentPageKey || currentPageKey !== msg.pageKey) return;
    chrome.runtime.sendMessage({ type: "getDetectedMedia" }, (response) => {
      if (!response) return;
      currentData = response;
      render();
    });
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

function initQuickActions(activeTab) {
  const bind = (id, msgBuilder, busyLabel, doneLabel) => {
    const btn = document.getElementById(id);
    if (!btn) return;
    const idleLabel = btn.textContent;
    btn.addEventListener("click", () => {
      btn.disabled = true;
      btn.textContent = busyLabel;
      chrome.runtime.sendMessage(msgBuilder(), (res) => {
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
}

function initDeepSearchToggle() {
  const group = document.getElementById("deep-search-group");
  const toggle = document.getElementById("deep-search-toggle");
  if (!group || !toggle) return;

  chrome.runtime.sendMessage({ type: "getDeepSearch" }, (response) => {
    if (!response?.supported) return;
    group.hidden = false;
    toggle.checked = Boolean(response.enabled);
  });

  toggle.addEventListener("change", () => {
    const requested = toggle.checked;
    chrome.runtime.sendMessage({ type: "toggleDeepSearch", enabled: requested }, (response) => {
      const effective = response?.enabled ?? requested;
      if (toggle.checked !== effective) toggle.checked = effective;
      if (response?.reason === "permission_denied") {
        group.title = tr("popup_deep_search_denied");
      }
    });
  });
}

function initTabs() {
  const buttons = document.querySelectorAll(".tab-btn");
  for (const btn of buttons) {
    btn.addEventListener("click", () => {
      const next = btn.dataset.tab || "page";
      if (next === activeTabName) return;
      activeTabName = next;
      for (const b of buttons) {
        const isCurrent = b.dataset.tab === next;
        b.classList.toggle("active", isCurrent);
        b.setAttribute("aria-selected", String(isCurrent));
      }
      stopQueuePolling();
      if (next === "downloads") {
        renderDownloadsTab();
        queuePollTimer = setInterval(renderDownloadsTab, 1500);
      } else if (next === "images") {
        scanAndRenderImages();
      } else {
        render();
      }
    });
  }
}

function stopQueuePolling() {
  if (queuePollTimer !== null) {
    clearInterval(queuePollTimer);
    queuePollTimer = null;
  }
}

window.addEventListener("unload", stopQueuePolling);

function determineState(data) {
  if (!data) return "loading";
  if (data.pageDetected?.platform) return "known_platform";
  if (data.media?.length > 0) return "media_detected";
  if (!data.snifferEnabled) return "sniffer_off";
  return "listening";
}

function render() {
  if (activeTabName !== "page") return;
  const state = determineState(currentData);
  const content = document.getElementById("content");
  document.querySelector(".popup").classList.toggle("dimmed", state === "sniffer_off");
  content.innerHTML = "";

  const renderers = {
    known_platform: renderKnownPlatform,
    media_detected: renderMediaDetected,
    listening: renderListening,
    sniffer_off: renderSnifferOff,
  };

  (renderers[state] || renderListening)(content);
}

function renderDownloadsTab() {
  if (activeTabName !== "downloads") return;
  const content = document.getElementById("content");
  document.querySelector(".popup").classList.remove("dimmed");
  chrome.runtime.sendMessage({ type: "getBridgeQueue" }, (res) => {
    if (activeTabName !== "downloads") return;
    content.innerHTML = "";
    if (!res?.ok) {
      content.innerHTML = `
        <div class="state-empty" role="status">
          <span class="state-title">${escapeHtml(tr("popup_queue_offline"))}</span>
        </div>
      `;
      return;
    }
    const items = Array.isArray(res.items) ? res.items : [];
    if (items.length === 0) {
      content.innerHTML = `
        <div class="state-empty" role="status">
          <span class="state-title">${escapeHtml(tr("popup_queue_empty"))}</span>
        </div>
      `;
      return;
    }
    const list = document.createElement("div");
    list.className = "queue-list";
    for (const item of items.slice(0, 30)) {
      const statusType = item?.status?.type || "Queued";
      const pct = Math.max(0, Math.min(100, Number(item.percent) || 0));
      const card = document.createElement("div");
      card.className = "queue-card";
      const badgeClass =
        statusType === "Active" ? "active" :
        statusType === "Complete" ? "complete" :
        statusType === "Error" ? "error" : "";
      const metaParts = [];
      if (item.speed) metaParts.push(item.speed);
      if (item.size_bytes > 0) metaParts.push(formatBytes(item.size_bytes));
      if (pct > 0 && statusType === "Active") metaParts.push(`${pct.toFixed(0)}%`);
      const title = item.title || item.url || `#${item.id}`;
      card.innerHTML = `
        <div class="queue-top">
          <span class="queue-title" title="${escapeHtml(title)}">${escapeHtml(title)}</span>
          <span class="queue-badge ${badgeClass}">${escapeHtml(statusType)}</span>
        </div>
        <div class="queue-bar"><div class="queue-bar-fill" style="width:${pct}%"></div></div>
        <div class="queue-bottom">
          <span class="queue-meta">${escapeHtml(metaParts.join(" · "))}</span>
          <div class="queue-actions"></div>
        </div>
      `;
      const actions = card.querySelector(".queue-actions");
      const addAction = (label, action, cls = "") => {
        const b = document.createElement("button");
        b.type = "button";
        b.className = `mini-btn ${cls}`.trim();
        b.textContent = label;
        b.addEventListener("click", () => {
          b.disabled = true;
          chrome.runtime.sendMessage({ type: "queueAction", id: item.id, action }, () => {
            renderDownloadsTab();
          });
        });
        actions.appendChild(b);
      };
      if (statusType === "Active" || statusType === "Queued") {
        addAction("Pause", "pause");
        addAction("Cancel", "cancel");
      } else if (statusType === "Paused") {
        addAction("Resume", "resume", "accent");
        addAction("Cancel", "cancel");
      } else if (statusType === "Error" || statusType === "Cancelled") {
        addAction("Retry", "retry", "accent");
        addAction("Remove", "remove");
      } else if (statusType === "Complete") {
        addAction("Remove", "remove");
      }
      list.appendChild(card);
    }
    content.appendChild(list);
  });
}

function scanAndRenderImages() {
  if (activeTabName !== "images") return;
  const content = document.getElementById("content");
  document.querySelector(".popup").classList.remove("dimmed");
  content.innerHTML = `<div class="state-empty"><div class="listening-dot"></div></div>`;
  chrome.runtime.sendMessage({ type: "scanPageImages", minSize: imageMinSize }, (res) => {
    if (activeTabName !== "images") return;
    scannedImages = Array.isArray(res?.images) ? res.images : [];
    imageTabUrl = res?.tabUrl || currentData?.tabUrl || "";
    selectedImages = new Set(scannedImages.map((i) => i.url));
    renderImagesList();
  });
}

function renderImagesList() {
  if (activeTabName !== "images") return;
  const content = document.getElementById("content");
  content.innerHTML = "";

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
    if (selectedImages.size === scannedImages.length) {
      selectedImages.clear();
    } else {
      selectedImages = new Set(scannedImages.map((i) => i.url));
    }
    renderImagesList();
  });

  toolbar.append(select, toggleAllBtn);
  content.appendChild(toolbar);

  if (scannedImages.length === 0) {
    const empty = document.createElement("div");
    empty.className = "state-empty";
    empty.innerHTML = `<span class="state-title">${escapeHtml(tr("popup_images_empty"))}</span>`;
    content.appendChild(empty);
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
      renderImagesList();
    });
    grid.appendChild(card);
  }
  content.appendChild(grid);

  const footer = document.createElement("div");
  footer.className = "image-footer";
  const sendBtn = document.createElement("button");
  sendBtn.type = "button";
  sendBtn.className = "primary-btn";
  sendBtn.disabled = selectedImages.size === 0;
  sendBtn.innerHTML = `<span class="btn-label">${escapeHtml(tr("popup_images_send", selectedImages.size))}</span>`;
  sendBtn.addEventListener("click", async () => {
    if (sendBtn.dataset.busy || selectedImages.size === 0) return;
    sendBtn.dataset.busy = "1";
    sendBtn.classList.add("sending");
    let sent = 0;
    for (const url of selectedImages) {
      const r = await sendToApp(url, "generic", { mediaType: "image" });
      if (r.ok) sent++;
    }
    sendBtn.classList.remove("sending");
    sendBtn.classList.add("success");
    sendBtn.querySelector(".btn-label").textContent = tr("popup_sent_n", sent);
    setTimeout(() => window.close(), 1000);
  });
  footer.appendChild(sendBtn);
  content.appendChild(footer);
}

function renderKnownPlatform(container) {
  const { pageDetected, tabUrl } = currentData;
  const domain = getDomainFromUrl(tabUrl);
  const label = getDownloadLabel(pageDetected.contentType);
  const meta = domain + (pageTitle ? " \u00b7 " + truncate(pageTitle, 35) : "");

  appendPrimaryButton(container, label, meta, (btn) => {
    handleDownload(btn, tabUrl, pageDetected.platform);
  });
}

function renderMediaDetected(container) {
  const { media } = currentData;
  const best = pickBestMedia(media);
  if (!best) { renderListening(container); return; }

  const hlsGroups = groupHlsManifests(media);
  const groups = [...hlsGroups.values()].filter(g => g.master);
  const nonHls = media.filter(m => m.mediaType !== "hls").filter(isListableMedia);
  const totalVideos = groups.length
    + nonHls.filter(m => m.mediaType === "video" || m.mediaType === "dash").length;

  const domain = getDomainFromUrl(currentData.tabUrl || best.url);
  const title = pageTitle ? truncate(pageTitle, 40) : domain;
  const countText = totalVideos > 1 ? tr("popup_videos_found", totalVideos) : tr("popup_video_found_one");
  const label = best.mediaType === "audio" ? tr("popup_send_audio") : tr("popup_send_default");

  appendPrimaryButton(container, label, title + " \u00b7 " + countText, (btn) => {
    handleDownload(btn, best.url, "generic", best);
  });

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
      <span class="state-hint">${escapeHtml(tr("popup_paused_hint"))}</span>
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
}

function appendMediaControls(container, media) {
  const hlsGroups = groupHlsManifests(media);
  const groups = [...hlsGroups.values()].filter(g => g.master);
  const nonHls = (media || []).filter(m => m.mediaType !== "hls").filter(isListableMedia);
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
      tr("popup_video_n", idx), domain,
      () => sendToApp(group.master.url, "generic", group.master)
    );
    list.appendChild(item);
    attachHlsSizeEstimate(item, group.master, domain);
    idx++;
  }

  const { pairs, singles } = pairTracks(directMedia);

  for (const pair of pairs) {
    const name = getFilenameFromUrl(pair.video.url);
    const meta = tr("popup_kind_av") + " \u00b7 " + tr("popup_pair_files", 2);
    list.appendChild(createMediaItem(name, meta, () => sendPair(pair)));
  }

  for (const entry of singles) {
    const name = getFilenameFromUrl(entry.url);
    const size = entry.sizeText || "";
    const meta = (entry.mediaType === "audio" ? tr("popup_kind_audio") : tr("popup_kind_video")) + (size ? " \u00b7 " + size : "");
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
      btn.innerHTML = SVG.checkStatic;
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
    btn.querySelector(".btn-label").textContent = tr("popup_sent");
    const summaryText = result.viaScheme ? tr("popup_sent_via_link") : formatCookieSummary(result.cookieSummary);
    const metaEl = btn.querySelector(".btn-meta");
    if (metaEl) metaEl.textContent = summaryText;
    setTimeout(() => window.close(), result.viaScheme ? 4000 : summaryText ? 1600 : 1000);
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

  container.querySelector('[data-action="retry"]').addEventListener("click", render);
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
      metaEl.textContent = `${fallbackMeta} \u00b7 ${tr("popup_size_approx", size)}`;
    })
    .catch(() => {});
}

async function sendBatch(groups) {
  let sent = 0;
  let failed = 0;

  for (const group of groups) {
    if (!group.master) continue;

    const msg = { type: "sendToOmniGet", url: group.master.url, platform: "generic" };
    if (currentData?.tabUrl) msg.referer = currentData.tabUrl;
    if (group.master.mediaType) msg.mediaType = group.master.mediaType;
    if (group.master.contentType) msg.contentType = group.master.contentType;
    if (group.master.hasManifest) {
      msg.hasManifest = true;
      msg.tabId = group.master.tabId;
      msg.frameId = group.master.frameId;
    }
    msg.openApp = isOpenAppEnabled();

    try {
      await new Promise((resolve) => {
        chrome.runtime.sendMessage(msg, (response) => {
          if (response?.ok) sent++; else failed++;
          resolve();
        });
      });
    } catch { failed++; }

    await new Promise(r => setTimeout(r, 200));
  }

  return { sent, failed, ok: failed === 0 };
}

function groupHlsManifests(media) {
  const hlsItems = (media || []).filter(m => m.mediaType === "hls");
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
      const maxTime = Math.max(...group.all.map(m => m.detectedAt));
      if (maxTime > latestTime) {
        latestTime = maxTime;
        bestGroup = group;
      }
    }

    if (bestGroup?.master) return bestGroup.master;
  }

  const videoItems = media.filter(m => m.mediaType === "video" && isListableMedia(m));
  if (videoItems.length > 0) {
    return videoItems.reduce((best, m) => m.contentLength > best.contentLength ? m : best, videoItems[0]);
  }

  const dashItems = media.filter(m => m.mediaType === "dash");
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
    return url.substring(0, 60) + "\u2026";
  } catch { return url.substring(0, 60) + "\u2026"; }
}

function truncate(str, max) {
  return str.length > max ? str.substring(0, max) + "\u2026" : str;
}

function escapeHtml(str) {
  const d = document.createElement("div");
  d.textContent = str;
  return d.innerHTML;
}

function initCookieCapture(activeTab) {
  const wrap = document.getElementById("cookie-capture");
  const btn = document.getElementById("cookie-capture-btn");
  const label = document.getElementById("cookie-capture-label");
  const hint = document.getElementById("cookie-capture-hint");
  if (!wrap || !btn || !label) return;

  const url = activeTab?.url ?? "";
  let isHttpish = false;
  try {
    const p = new URL(url);
    isHttpish = p.protocol === "http:" || p.protocol === "https:";
  } catch {}

  if (!isHttpish) {
    wrap.dataset.state = "hidden";
    return;
  }

  let busy = false;
  btn.addEventListener("click", async () => {
    if (busy) return;
    busy = true;
    btn.disabled = true;
    btn.removeAttribute("data-state");
    label.textContent = tr("popup_ck_saving");

    const result = await captureCookiesForTab(activeTab);
    busy = false;
    btn.disabled = false;

    if (result.ok) {
      btn.dataset.state = "success";
      label.textContent = tr("popup_ck_saved", result.cookie_count);
      if (hint) hint.textContent = tr("popup_ck_meta", result.domain, result.platform_kind.replace("_", " "));
      setTimeout(() => {
        btn.removeAttribute("data-state");
        label.textContent = tr("popup_ck_btn");
        if (hint) hint.textContent = tr("popup_ck_hint");
      }, 3500);
    } else {
      btn.dataset.state = "error";
      label.textContent = explainFailure(result);
      setTimeout(() => {
        btn.removeAttribute("data-state");
        label.textContent = tr("popup_ck_btn");
      }, 4000);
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
