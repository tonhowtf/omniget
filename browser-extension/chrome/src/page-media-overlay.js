(() => {
  if (window.__omnigetOverlayLoaded) return;
  window.__omnigetOverlayLoaded = true;

  const MIN_W = 200;
  const MIN_H = 112;
  const FADE_IDLE_MS = 1500;
  const HIDE_IDLE_MS = 3000;
  const SCAN_DEBOUNCE_MS = 150;
  const DISABLED_SITES_KEY = "omniget_overlay_disabled_sites";
  const CORNERS_KEY = "omniget_overlay_corners";
  const HIDE_FULLSCREEN_KEY = "omniget_overlay_hide_fullscreen";

  const SITE_HOST = (location.hostname || "").toLowerCase().replace(/^www\./, "");
  const IS_TOP_FRAME = window === window.top;

  const hosts = new WeakMap();
  const hiddenVideos = new WeakSet();
  const nativeBars = new WeakSet();
  const downloadedUrls = new Map();
  const activeControllers = new Set();

  let hideInFullscreen = true;
  let siteDisabled = false;
  let storeExcluded = false;
  let savedCorner = "top-right";
  let scanTimer = null;
  let scanRaf = null;

  const LOOP_SVG = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 4a8 8 0 1 0 7.75 10"/><path d="M12 8v7m0 0-3-3m3 3 3-3"/></svg>`;
  const CHEVRON_SVG = `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" aria-hidden="true"><path d="M6 8l4 4 4-4"/></svg>`;

  function formatBytesShort(bytes) {
    const n = Number(bytes);
    if (!Number.isFinite(n) || n <= 0) return "";
    if (n >= 1024 * 1024 * 1024) return `${(n / (1024 * 1024 * 1024)).toFixed(1)} GB`;
    if (n >= 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MB`;
    if (n >= 1024) return `${Math.round(n / 1024)} KB`;
    return `${n} B`;
  }

  function formatTimestamp(sec) {
    const s = Math.max(0, Math.floor(Number(sec) || 0));
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const r = s % 60;
    const mm = String(m).padStart(h > 0 ? 2 : 1, "0");
    const ss = String(r).padStart(2, "0");
    return h > 0 ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
  }

  function isFullscreenActive() {
    return Boolean(
      document.fullscreenElement ||
      document.webkitFullscreenElement ||
      document.mozFullScreenElement
    );
  }

  function siteConfig() {
    if (!IS_TOP_FRAME) return null;
    const host = location.hostname.toLowerCase();
    if (host === "youtu.be" || host === "youtube.com" || host.endsWith(".youtube.com")) {
      if (storeExcluded) return null;
      return {
        id: "youtube",
        supportsSubtitles: true,
        selectors: [
          "ytd-watch-metadata #top-level-buttons-computed",
          "#actions ytd-menu-renderer #top-level-buttons-computed",
          "ytd-reel-video-renderer[is-active] #actions",
        ],
        resolveUrl(bar) {
          const reel = bar.closest("ytd-reel-video-renderer");
          if (reel) {
            const vid = reel.getAttribute("video-id");
            if (vid) return `https://www.youtube.com/shorts/${vid}`;
          }
          return location.href;
        },
      };
    }
    if (host === "x.com" || host.endsWith(".x.com") || host === "twitter.com" || host.endsWith(".twitter.com")) {
      return {
        id: "x",
        supportsImages: true,
        selectors: ['article[data-testid="tweet"] [role="group"]'],
        resolveUrl(bar) {
          const art = bar.closest('article[data-testid="tweet"]');
          const link = art?.querySelector('a[href*="/status/"]');
          return link?.href ? link.href.split("?")[0] : location.href;
        },
        extractImages(bar) {
          const art = bar.closest('article[data-testid="tweet"]');
          if (!art) return [];
          return Array.from(art.querySelectorAll('img[src*="pbs.twimg.com/media/"]'))
            .map((img) => {
              try {
                const u = new URL(img.src);
                u.searchParams.set("name", "orig");
                return u.toString();
              } catch {
                return img.src;
              }
            })
            .filter(Boolean);
        },
      };
    }
    if (host === "bilibili.com" || host.endsWith(".bilibili.com")) {
      return {
        id: "bilibili",
        supportsSubtitles: true,
        selectors: [".video-toolbar-left", ".video-toolbar-left-main"],
        resolveUrl: () => location.href,
      };
    }
    if (host === "tiktok.com" || host.endsWith(".tiktok.com")) {
      return {
        id: "tiktok",
        supportsSubtitles: true,
        selectors: ['[data-e2e="browse-video"] [class*="ActionItemContainer"]', 'section[class*="ActionBarContainer"]'],
        resolveUrl(bar) {
          const card = bar.closest('[data-e2e="recommend-list-item-container"], article');
          const link = card?.querySelector('a[href*="/video/"], a[href*="/photo/"]');
          return link?.href ? link.href.split("?")[0] : location.href;
        },
      };
    }
    if (host === "instagram.com" || host.endsWith(".instagram.com")) {
      return {
        id: "instagram",
        selectors: ["article section:has(svg)"],
        resolveUrl(bar) {
          const art = bar.closest("article");
          const link = art?.querySelector('a[href*="/p/"], a[href*="/reel/"], a[href*="/reels/"]');
          return link?.href ? link.href.split("?")[0] : location.href;
        },
      };
    }
    if (host === "facebook.com" || host.endsWith(".facebook.com")) {
      return {
        id: "facebook",
        selectors: ["[data-video-id]"],
        resolveUrl(bar) {
          const id = bar.getAttribute("data-video-id");
          return id ? `https://www.facebook.com/watch/?v=${id}` : location.href;
        },
      };
    }
    if (host === "xiaohongshu.com" || host.endsWith(".xiaohongshu.com")) {
      return {
        id: "xhs",
        supportsImages: true,
        selectors: [".engage-bar-style .interactions", ".note-scroller .interact-container"],
        resolveUrl: () => location.href,
        extractImages() {
          return Array.from(document.querySelectorAll(".note-slider-img img, .swiper-slide img"))
            .map((img) => img.src)
            .filter((src) => src && /^https?:\/\//i.test(src));
        },
      };
    }
    return null;
  }

  function findAllVideos(root, out = []) {
    if (!root) return out;
    let elements = [];
    try {
      elements = root.querySelectorAll ? root.querySelectorAll("*") : [];
    } catch {
      return out;
    }
    for (const el of elements) {
      if (el.tagName === "VIDEO") {
        out.push(el);
      }
      if (el.shadowRoot) {
        findAllVideos(el.shadowRoot, out);
      }
    }
    return out;
  }

  function collectDomTracks(video) {
    const out = [];
    if (!video) return out;
    try {
      for (const track of video.querySelectorAll('track[kind="subtitles"], track[kind="captions"], track[src]')) {
        const src = track.src || track.getAttribute("src") || "";
        if (!src || !/^https?:\/\//i.test(src)) continue;
        out.push({
          url: src,
          lang: track.srclang || "",
          label: track.label || track.srclang || "Subtitle",
          format: /\.srt(\?|$)/i.test(src) ? "srt" : "vtt",
        });
      }
    } catch {}
    return out;
  }

  function isSkippedVideo(video) {
    if (!video || hiddenVideos.has(video)) return true;
    if (video.closest?.("ytd-miniplayer")) return true;
    // WHY: Skip decorative muted GIF-like looping clips shorter than 15 seconds.
    if (
      video.loop &&
      video.muted &&
      Number.isFinite(video.duration) &&
      video.duration > 0 &&
      video.duration < 15
    ) {
      return true;
    }
    return false;
  }

  function checkDownloaded(url, onResult) {
    if (!url || !/^https?:\/\//i.test(url)) return;
    if (downloadedUrls.has(url)) {
      onResult(downloadedUrls.get(url));
      return;
    }
    try {
      chrome.runtime.sendMessage({ type: "checkUrlDownloaded", url }, (res) => {
        const hit = Boolean(res?.downloaded);
        downloadedUrls.set(url, hit);
        onResult(hit);
      });
    } catch {}
  }

  function sendAction(payload, btn, labelEl, idleText) {
    btn.classList.add("busy");
    try {
      chrome.runtime.sendMessage(payload, (res) => {
        btn.classList.remove("busy");
        if (res?.ok) {
          btn.classList.add("sent");
          labelEl.textContent = "Sent!";
          setTimeout(() => {
            btn.classList.remove("sent");
            labelEl.textContent = idleText;
          }, 1800);
        }
      });
    } catch {
      btn.classList.remove("busy");
    }
  }

  function disableSiteOverlay() {
    siteDisabled = true;
    for (const ctrl of activeControllers) ctrl.hideImmediate();
    if (!SITE_HOST) return;
    try {
      chrome.storage?.local?.get?.(DISABLED_SITES_KEY, (data) => {
        const list = Array.isArray(data?.[DISABLED_SITES_KEY]) ? data[DISABLED_SITES_KEY] : [];
        if (!list.includes(SITE_HOST)) {
          chrome.storage.local.set({ [DISABLED_SITES_KEY]: [...list, SITE_HOST] });
        }
      });
    } catch {}
  }

  function saveCornerForSite(corner) {
    savedCorner = corner;
    if (!SITE_HOST) return;
    try {
      chrome.storage?.local?.get?.(CORNERS_KEY, (data) => {
        const map = { ...(data?.[CORNERS_KEY] || {}), [SITE_HOST]: corner };
        chrome.storage.local.set({ [CORNERS_KEY]: map });
      });
    } catch {}
  }

  function buildControl({
    getUrl,
    getVideo = null,
    getImages = null,
    supportsSubtitles = true,
    compact = false,
    draggable = false,
    onHideVideo = null,
    onCornerChange = null,
    onPopoverToggle = null,
  }) {
    const host = document.createElement("omniget-media-button");
    const shadow = host.attachShadow({ mode: "closed" });
    const style = document.createElement("style");
    style.textContent = `
      :host { all: initial; }
      .wrap {
        position: relative;
        display: inline-flex;
        align-items: center;
        font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
        user-select: none;
        transition: opacity 200ms ease;
      }
      .wrap.faint { opacity: 0.35; }
      .pill {
        display: inline-flex;
        align-items: center;
        border: 1px solid rgba(255,255,255,0.16);
        background: rgba(18,18,22,0.82);
        border-radius: 999px;
        backdrop-filter: blur(12px);
        -webkit-backdrop-filter: blur(12px);
        box-shadow: 0 6px 20px rgba(0,0,0,0.34);
        overflow: hidden;
      }
      .drag-grip {
        display: ${draggable ? "inline-flex" : "none"};
        align-items: center;
        justify-content: center;
        padding: 6px 4px 6px 7px;
        color: rgba(255,255,255,0.45);
        cursor: grab;
        font-size: 11px;
        line-height: 1;
      }
      .drag-grip:active { cursor: grabbing; color: #fff; }
      .main-btn, .menu-btn {
        display: inline-flex;
        align-items: center;
        gap: 5px;
        border: 0;
        background: transparent;
        color: #f4f4f5;
        font: 600 ${compact ? "12px" : "12px"}/1 inherit;
        cursor: pointer;
        transition: background 120ms ease, color 120ms ease;
      }
      .main-btn { padding: 6px ${draggable ? "8px 6px 4px" : "10px"}; }
      .menu-btn { padding: 6px 8px 6px 6px; border-left: 1px solid rgba(255,255,255,0.12); }
      .main-btn:hover, .menu-btn:hover { background: #F04E23; color: #fff; }
      .main-btn.sent { background: #22c55e; color: #fff; }
      .main-btn.done { color: #86efac; }
      .main-btn.busy { opacity: 0.7; }
      svg { width: 13px; height: 13px; flex-shrink: 0; }
      .popover {
        position: absolute;
        top: calc(100% + 6px);
        right: 0;
        width: 248px;
        background: rgba(18,18,22,0.96);
        color: #f3f4f6;
        border: 1px solid rgba(255,255,255,0.14);
        border-radius: 12px;
        padding: 6px;
        box-shadow: 0 14px 36px rgba(0,0,0,0.52);
        backdrop-filter: blur(16px);
        display: none;
        flex-direction: column;
        gap: 4px;
        z-index: 2147483647;
      }
      .popover.open { display: flex; }
      .pop-tabs {
        display: grid;
        grid-template-columns: repeat(3, 1fr);
        gap: 2px;
        padding: 2px;
        background: rgba(255,255,255,0.06);
        border-radius: 8px;
      }
      .pop-tab {
        border: 0;
        background: transparent;
        color: rgba(255,255,255,0.68);
        font: 600 11px/1.2 inherit;
        padding: 5px 4px;
        border-radius: 6px;
        cursor: pointer;
      }
      .pop-tab.active { background: rgba(255,255,255,0.14); color: #fff; }
      .pop-body {
        display: flex;
        flex-direction: column;
        gap: 2px;
        max-height: 185px;
        overflow-y: auto;
      }
      .pop-empty {
        padding: 10px 8px;
        font: 500 11px/1.3 inherit;
        color: rgba(255,255,255,0.55);
        text-align: center;
      }
      .item {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 8px;
        width: 100%;
        padding: 6px 8px;
        border: 0;
        border-radius: 7px;
        background: transparent;
        color: #f3f4f6;
        font: 500 12px/1.25 inherit;
        text-align: left;
        cursor: pointer;
      }
      .item:hover { background: rgba(255,255,255,0.1); }
      .item-main { display: flex; align-items: center; gap: 6px; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .badge {
        font: 600 10px/1 inherit;
        padding: 2px 5px;
        border-radius: 4px;
        background: rgba(255,255,255,0.1);
        color: rgba(255,255,255,0.82);
        text-transform: uppercase;
        flex-shrink: 0;
      }
      .meta {
        font: 500 11px/1 inherit;
        color: rgba(255,255,255,0.58);
        flex-shrink: 0;
      }
      .pop-divider {
        height: 1px;
        background: rgba(255,255,255,0.1);
        margin: 2px 0;
      }
      .pop-footer {
        display: flex;
        flex-direction: column;
        gap: 2px;
      }
      .item.muted { color: rgba(255,255,255,0.7); font-size: 11px; }
    `;

    const wrap = document.createElement("div");
    wrap.className = "wrap";

    const pill = document.createElement("div");
    pill.className = "pill";

    const grip = document.createElement("span");
    grip.className = "drag-grip";
    grip.textContent = "⋮⋮";
    grip.title = "Drag to move corner";

    const mainBtn = document.createElement("button");
    mainBtn.type = "button";
    mainBtn.className = "main-btn";
    mainBtn.innerHTML = `${LOOP_SVG}<span>OmniGet</span>`;
    const labelEl = mainBtn.querySelector("span");

    const menuBtn = document.createElement("button");
    menuBtn.type = "button";
    menuBtn.className = "menu-btn";
    menuBtn.setAttribute("aria-label", "Formats and OmniGet options");
    menuBtn.innerHTML = CHEVRON_SVG;

    const popover = document.createElement("div");
    popover.className = "popover";

    let activePopTab = "video";
    let lookupLoaded = false;
    let lookupData = null;
    let sniffedData = { media: [], subtitles: [] };

    const popTabs = document.createElement("div");
    popTabs.className = "pop-tabs";
    const tabNames = [
      ["video", "Video"],
      ["audio", "Audio"],
      ["subtitles", "Subtitles"],
    ];
    const tabBtns = new Map();
    for (const [id, text] of tabNames) {
      const tb = document.createElement("button");
      tb.type = "button";
      tb.className = `pop-tab${id === activePopTab ? " active" : ""}`;
      tb.textContent = text;
      tb.addEventListener("click", (e) => {
        e.preventDefault();
        e.stopPropagation();
        activePopTab = id;
        for (const [k, b] of tabBtns) b.classList.toggle("active", k === id);
        renderPopBody();
      });
      tabBtns.set(id, tb);
      popTabs.appendChild(tb);
    }

    const popBody = document.createElement("div");
    popBody.className = "pop-body";

    const popDivider = document.createElement("div");
    popDivider.className = "pop-divider";

    const popFooter = document.createElement("div");
    popFooter.className = "pop-footer";

    popover.append(popTabs, popBody, popDivider, popFooter);

    function createRow(labelText, { badge = "", meta = "", muted = false, onClick }) {
      const b = document.createElement("button");
      b.type = "button";
      b.className = muted ? "item muted" : "item";
      const left = document.createElement("span");
      left.className = "item-main";
      if (badge) {
        const bg = document.createElement("span");
        bg.className = "badge";
        bg.textContent = badge;
        left.appendChild(bg);
      }
      const txt = document.createElement("span");
      txt.textContent = labelText;
      left.appendChild(txt);
      b.appendChild(left);
      if (meta) {
        const m = document.createElement("span");
        m.className = "meta";
        m.textContent = meta;
        b.appendChild(m);
      }
      b.addEventListener("click", (e) => {
        e.preventDefault();
        e.stopPropagation();
        closePopover();
        onClick();
      });
      return b;
    }

    function currentReferer() {
      return IS_TOP_FRAME ? location.href : (document.referrer || location.href);
    }

    function sendDownload(extra = {}) {
      const url = extra.url || getUrl();
      const video = typeof getVideo === "function" ? getVideo() : null;
      const domSubs = collectDomTracks(video).map((s) => s.url);
      const sniffedSubs = (sniffedData.subtitles || []).map((s) => s.url);
      const subtitles = [...new Set([...sniffedSubs, ...domSubs])];
      const payload = {
        type: "sendToOmniGet",
        url,
        referer: currentReferer(),
        frameUrl: location.href,
        title: document.title || "",
        ...extra,
      };
      if (subtitles.length > 0 && !payload.subtitles) {
        payload.subtitles = subtitles;
      }
      sendAction(payload, mainBtn, labelEl, "OmniGet");
    }

    function renderPopBody() {
      popBody.replaceChildren();
      const choices = Array.isArray(lookupData?.choices) ? lookupData.choices : [];
      const lookupSubs = Array.isArray(lookupData?.subtitles) ? lookupData.subtitles : [];
      const video = typeof getVideo === "function" ? getVideo() : null;

      if (activePopTab === "video") {
        const videoChoices = choices.filter((c) => !c.audio);
        if (videoChoices.length > 0) {
          for (const c of videoChoices.slice(0, 8)) {
            const codec = c.vcodec ? c.vcodec.split(".")[0] : c.ext || "";
            const sizeTxt = c.size ? `${c.approx ? "~" : ""}${formatBytesShort(c.size)}` : "";
            popBody.appendChild(
              createRow(c.label || (c.height ? `${c.height}p` : "Video"), {
                badge: codec,
                meta: sizeTxt,
                onClick: () => sendDownload({ formatId: c.id }),
              })
            );
          }
        } else {
          popBody.appendChild(
            createRow("Best quality", {
              badge: "AUTO",
              onClick: () => sendDownload(),
            })
          );
          const streams = (sniffedData.media || []).filter(
            (m) => m.mediaType === "hls" || m.mediaType === "dash" || m.mediaType === "video"
          );
          for (const m of streams.slice(0, 5)) {
            const kind = (m.mediaType || "video").toUpperCase();
            popBody.appendChild(
              createRow(m.label || m.url.split("/").pop()?.split("?")[0] || "Stream", {
                badge: kind,
                meta: m.sizeText || "",
                onClick: () =>
                  sendDownload({
                    url: m.url,
                    mediaType: m.mediaType,
                    contentType: m.contentType,
                    hasManifest: Boolean(m.hasManifest),
                    tabId: m.tabId,
                    frameId: m.frameId,
                  }),
              })
            );
          }
          if (!lookupLoaded) {
            const loading = document.createElement("div");
            loading.className = "pop-empty";
            loading.textContent = "Checking formats in OmniGet…";
            popBody.appendChild(loading);
          }
        }
      } else if (activePopTab === "audio") {
        const audioChoices = choices.filter((c) => c.audio);
        if (audioChoices.length > 0) {
          for (const c of audioChoices.slice(0, 6)) {
            const sizeTxt = c.size ? `${c.approx ? "~" : ""}${formatBytesShort(c.size)}` : "";
            popBody.appendChild(
              createRow(c.label || "Audio", {
                badge: c.ext || c.acodec || "AUDIO",
                meta: sizeTxt,
                onClick: () => sendDownload({ formatId: c.id, downloadMode: "audio" }),
              })
            );
          }
        } else {
          popBody.appendChild(
            createRow("Download Audio Only", {
              badge: "AUDIO",
              onClick: () => sendDownload({ downloadMode: "audio" }),
            })
          );
        }
      } else {
        const domSubs = collectDomTracks(video);
        const sniffedSubs = sniffedData.subtitles || [];
        const allDirectSubs = [];
        const seenSub = new Set();
        for (const s of [...sniffedSubs, ...domSubs]) {
          if (!s?.url || seenSub.has(s.url)) continue;
          seenSub.add(s.url);
          allDirectSubs.push(s);
        }

        if (allDirectSubs.length > 0) {
          for (const s of allDirectSubs.slice(0, 8)) {
            popBody.appendChild(
              createRow(s.label || s.lang || "Subtitle", {
                badge: (s.format || "vtt").toUpperCase(),
                meta: s.lang || "",
                onClick: () =>
                  sendDownload({
                    url: s.url,
                    platform: "direct_file",
                    mediaType: "subtitle",
                  }),
              })
            );
          }
        } else if (lookupSubs.length > 0) {
          for (const s of lookupSubs.slice(0, 8)) {
            popBody.appendChild(
              createRow(s.name || s.lang, {
                badge: s.auto ? "AUTO" : "SUB",
                meta: s.lang,
                onClick: () =>
                  sendAction(
                    { type: "downloadSubtitles", url: getUrl(), referer: currentReferer(), title: document.title || "" },
                    mainBtn,
                    labelEl,
                    "OmniGet"
                  ),
              })
            );
          }
        } else if (supportsSubtitles) {
          popBody.appendChild(
            createRow("Download Subtitles (.srt)", {
              badge: "SRT",
              onClick: () =>
                sendAction(
                  { type: "downloadSubtitles", url: getUrl(), referer: currentReferer(), title: document.title || "" },
                  mainBtn,
                  labelEl,
                  "OmniGet"
                ),
            })
          );
        } else {
          const empty = document.createElement("div");
          empty.className = "pop-empty";
          empty.textContent = "No subtitles detected";
          popBody.appendChild(empty);
        }
      }

      popFooter.replaceChildren();
      if (video && Number.isFinite(video.currentTime) && video.currentTime >= 1) {
        const sec = Math.floor(video.currentTime);
        popFooter.appendChild(
          createRow(`Download from ${formatTimestamp(sec)}`, {
            badge: "CLIP",
            onClick: () => sendDownload({ startSeconds: sec }),
          })
        );
      }
      popFooter.appendChild(
        createRow("Send to AI (transcript + frames)", {
          onClick: () =>
            sendAction(
              { type: "shareVideoToAi", url: getUrl(), referer: currentReferer(), title: document.title || "" },
              mainBtn,
              labelEl,
              "OmniGet"
            ),
        })
      );
      if (typeof getImages === "function") {
        popFooter.appendChild(
          createRow("Download Original Images", {
            onClick: () => {
              const imgs = getImages();
              if (!imgs.length) return;
              sendAction(
                { type: "sendImageBatch", urls: imgs, referer: currentReferer(), title: document.title || "" },
                mainBtn,
                labelEl,
                "OmniGet"
              );
            },
          })
        );
      }
      if (typeof onHideVideo === "function") {
        popFooter.appendChild(
          createRow("Hide on this video", {
            muted: true,
            onClick: () => onHideVideo(),
          })
        );
      }
      if (SITE_HOST) {
        popFooter.appendChild(
          createRow(`Off on ${SITE_HOST}`, {
            muted: true,
            onClick: () => disableSiteOverlay(),
          })
        );
      }
    }

    function openPopover() {
      popover.classList.add("open");
      onPopoverToggle?.(true);
      renderPopBody();
      try {
        chrome.runtime.sendMessage(
          { type: "getOverlayMediaInfo", url: getUrl(), pageUrl: currentReferer() },
          (res) => {
            if (res) {
              sniffedData = {
                media: Array.isArray(res.media) ? res.media : [],
                subtitles: Array.isArray(res.subtitles) ? res.subtitles : [],
              };
              renderPopBody();
            }
          }
        );
      } catch {}
      if (!lookupLoaded) {
        try {
          chrome.runtime.sendMessage(
            { type: "lookupVideoFormats", url: getUrl(), referer: currentReferer() },
            (res) => {
              lookupLoaded = true;
              if (res?.ok && res.state === "ready") {
                lookupData = res;
              }
              renderPopBody();
            }
          );
        } catch {
          lookupLoaded = true;
          renderPopBody();
        }
      }
    }

    function closePopover() {
      if (!popover.classList.contains("open")) return;
      popover.classList.remove("open");
      onPopoverToggle?.(false);
    }

    if (draggable && typeof onCornerChange === "function") {
      let dragging = false;
      grip.addEventListener("pointerdown", (e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        e.stopPropagation();
        dragging = true;
        grip.setPointerCapture?.(e.pointerId);
      });
      grip.addEventListener("pointermove", (e) => {
        if (!dragging) return;
        const video = typeof getVideo === "function" ? getVideo() : null;
        if (!video) return;
        const rect = video.getBoundingClientRect();
        const horiz = e.clientX < rect.left + rect.width / 2 ? "left" : "right";
        const vert = e.clientY < rect.top + rect.height / 2 ? "top" : "bottom";
        onCornerChange(`${vert}-${horiz}`, false);
      });
      const stopDrag = (e) => {
        if (!dragging) return;
        dragging = false;
        grip.releasePointerCapture?.(e.pointerId);
        const video = typeof getVideo === "function" ? getVideo() : null;
        if (!video) return;
        const rect = video.getBoundingClientRect();
        const horiz = e.clientX < rect.left + rect.width / 2 ? "left" : "right";
        const vert = e.clientY < rect.top + rect.height / 2 ? "top" : "bottom";
        onCornerChange(`${vert}-${horiz}`, true);
      };
      grip.addEventListener("pointerup", stopDrag);
      grip.addEventListener("pointercancel", stopDrag);
    }

    mainBtn.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      sendDownload();
    });

    menuBtn.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      if (popover.classList.contains("open")) closePopover();
      else openPopover();
    });

    document.addEventListener("click", () => closePopover());
    document.addEventListener(
      "keydown",
      (e) => {
        if (e.key === "Escape" && popover.classList.contains("open")) {
          e.stopPropagation();
          closePopover();
        }
      },
      true
    );

    const initialUrl = getUrl();
    checkDownloaded(initialUrl, (isDone) => {
      if (isDone) {
        mainBtn.classList.add("done");
        labelEl.textContent = "Saved";
      }
    });

    pill.append(grip, mainBtn, menuBtn);
    wrap.append(pill, popover);
    shadow.append(style, wrap);
    return {
      host,
      wrap,
      isPopoverOpen: () => popover.classList.contains("open"),
      closePopover,
    };
  }

  function injectNativeButtons() {
    if (siteDisabled || storeExcluded) return false;
    const cfg = siteConfig();
    if (!cfg) return false;
    let injectedAny = false;
    for (const sel of cfg.selectors) {
      let bars = [];
      try {
        bars = Array.from(document.querySelectorAll(sel));
      } catch {}
      for (const bar of bars) {
        if (nativeBars.has(bar)) {
          injectedAny = true;
          continue;
        }
        nativeBars.add(bar);
        const { host } = buildControl({
          getUrl: () => cfg.resolveUrl(bar),
          getImages: cfg.supportsImages && cfg.extractImages ? () => cfg.extractImages(bar) : null,
          supportsSubtitles: Boolean(cfg.supportsSubtitles),
          compact: true,
        });
        host.style.display = "inline-flex";
        host.style.alignItems = "center";
        host.style.marginLeft = "6px";
        host.style.zIndex = "9999";
        bar.appendChild(host);
        injectedAny = true;
      }
    }
    return injectedAny;
  }

  function positionHost(video, host, corner) {
    if (siteDisabled || storeExcluded || isSkippedVideo(video)) {
      host.style.display = "none";
      return false;
    }
    if (hideInFullscreen && isFullscreenActive()) {
      host.style.display = "none";
      return false;
    }
    const rect = video.getBoundingClientRect();
    if (rect.width < MIN_W || rect.height < MIN_H || rect.bottom < 0 || rect.top > window.innerHeight) {
      host.style.display = "none";
      return false;
    }
    const pillW = 148;
    const pillH = 32;
    const pad = 10;
    const isLeft = corner.endsWith("left");
    const isBottom = corner.startsWith("bottom");
    const top = isBottom ? rect.bottom - pillH - pad : rect.top + pad;
    const left = isLeft ? rect.left + pad : rect.right - pillW - pad;

    host.style.top = `${Math.max(8, Math.min(window.innerHeight - pillH - 8, Math.round(top)))}px`;
    host.style.left = `${Math.max(8, Math.min(window.innerWidth - pillW - 8, Math.round(left)))}px`;
    host.style.display = "block";
    return true;
  }

  const intersectionObserver =
    typeof IntersectionObserver !== "undefined"
      ? new IntersectionObserver((entries) => {
          for (const entry of entries) {
            const ctrl = hosts.get(entry.target);
            if (!ctrl) continue;
            if (!entry.isIntersecting) ctrl.hideImmediate();
          }
        })
      : null;

  const resizeObserver =
    typeof ResizeObserver !== "undefined"
      ? new ResizeObserver((entries) => {
          for (const entry of entries) {
            const ctrl = hosts.get(entry.target);
            if (ctrl?.isVisible()) ctrl.reposition();
          }
        })
      : null;

  function attachVideoOverlay(video) {
    if (hosts.has(video) || isSkippedVideo(video)) return;
    let corner = savedCorner;
    let fadeTimer = null;
    let hideTimer = null;
    let hovered = false;

    const clearTimers = () => {
      if (fadeTimer) { clearTimeout(fadeTimer); fadeTimer = null; }
      if (hideTimer) { clearTimeout(hideTimer); hideTimer = null; }
    };

    const control = buildControl({
      getUrl: () =>
        video.currentSrc && /^https?:\/\//i.test(video.currentSrc) ? video.currentSrc : location.href,
      getVideo: () => video,
      supportsSubtitles: true,
      draggable: true,
      onHideVideo: () => {
        hiddenVideos.add(video);
        controller.hideImmediate();
      },
      onCornerChange: (nextCorner, persist) => {
        corner = nextCorner;
        positionHost(video, control.host, corner);
        if (persist) saveCornerForSite(nextCorner);
      },
      onPopoverToggle: (open) => {
        if (open) {
          clearTimers();
          control.wrap.classList.remove("faint");
        } else {
          scheduleFadeAndHide();
        }
      },
    });

    const host = control.host;
    host.style.position = "fixed";
    host.style.zIndex = "2147483646";
    host.style.pointerEvents = "auto";
    host.style.display = "none";
    document.documentElement.appendChild(host);

    const scheduleFadeAndHide = () => {
      clearTimers();
      if (hovered || control.isPopoverOpen()) return;
      fadeTimer = setTimeout(() => {
        control.wrap.classList.add("faint");
      }, FADE_IDLE_MS);
      hideTimer = setTimeout(() => {
        if (!hovered && !control.isPopoverOpen()) {
          host.style.display = "none";
          control.wrap.classList.remove("faint");
        }
      }, HIDE_IDLE_MS);
    };

    const show = () => {
      if (!positionHost(video, host, corner)) return;
      control.wrap.classList.remove("faint");
      scheduleFadeAndHide();
    };

    const controller = {
      isVisible: () => host.style.display !== "none",
      reposition: () => positionHost(video, host, corner),
      hideImmediate: () => {
        clearTimers();
        control.closePopover();
        host.style.display = "none";
        control.wrap.classList.remove("faint");
      },
    };

    hosts.set(video, controller);
    activeControllers.add(controller);
    intersectionObserver?.observe(video);
    resizeObserver?.observe(video);

    video.addEventListener("mouseenter", show, { passive: true });
    video.addEventListener("mousemove", show, { passive: true });
    video.addEventListener("focus", show, { passive: true });
    video.addEventListener("mouseleave", scheduleFadeAndHide, { passive: true });
    host.addEventListener("mouseenter", () => {
      hovered = true;
      clearTimers();
      control.wrap.classList.remove("faint");
    }, { passive: true });
    host.addEventListener("mouseleave", () => {
      hovered = false;
      scheduleFadeAndHide();
    }, { passive: true });
  }

  function scan() {
    if (siteDisabled || storeExcluded) return;
    const hasNative = injectNativeButtons();
    if (!hasNative) {
      for (const v of findAllVideos(document)) {
        attachVideoOverlay(v);
      }
    }
  }

  function scheduleScan() {
    if (scanTimer !== null || siteDisabled || storeExcluded) return;
    scanTimer = setTimeout(() => {
      scanTimer = null;
      if (scanRaf !== null) cancelAnimationFrame(scanRaf);
      scanRaf = requestAnimationFrame(() => {
        scanRaf = null;
        scan();
      });
    }, SCAN_DEBOUNCE_MS);
  }

  function handleFullscreenChange() {
    if (hideInFullscreen && isFullscreenActive()) {
      for (const ctrl of activeControllers) ctrl.hideImmediate();
    }
  }

  document.addEventListener("fullscreenchange", handleFullscreenChange, { passive: true });
  document.addEventListener("webkitfullscreenchange", handleFullscreenChange, { passive: true });

  function startObserver() {
    if (siteDisabled || storeExcluded) return;
    scan();
    const observer = new MutationObserver(scheduleScan);
    observer.observe(document.documentElement, { childList: true, subtree: true });
  }

  try {
    chrome.runtime.sendMessage({ type: "getOverlayConfig", url: location.href }, (cfg) => {
      if (cfg?.storeExcluded) {
        storeExcluded = true;
        return;
      }
      if (typeof cfg?.hideInFullscreen === "boolean") {
        hideInFullscreen = cfg.hideInFullscreen;
      }
      chrome.storage?.local?.get?.([DISABLED_SITES_KEY, CORNERS_KEY, HIDE_FULLSCREEN_KEY], (data) => {
        const disabled = Array.isArray(data?.[DISABLED_SITES_KEY]) ? data[DISABLED_SITES_KEY] : [];
        siteDisabled = Boolean(SITE_HOST && disabled.includes(SITE_HOST));
        const corners = data?.[CORNERS_KEY] || {};
        if (SITE_HOST && typeof corners[SITE_HOST] === "string") {
          savedCorner = corners[SITE_HOST];
        }
        if (typeof data?.[HIDE_FULLSCREEN_KEY] === "boolean") {
          hideInFullscreen = data[HIDE_FULLSCREEN_KEY];
        }
        startObserver();
      });
    });
  } catch {
    startObserver();
  }
})();
