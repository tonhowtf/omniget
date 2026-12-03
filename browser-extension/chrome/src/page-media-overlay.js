(() => {
  if (window.__omnigetOverlayLoaded) return;
  window.__omnigetOverlayLoaded = true;

  const MIN_W = 200;
  const MIN_H = 120;
  const hosts = new WeakMap();
  const nativeBars = new WeakSet();
  const downloadedUrls = new Map();

  function siteConfig() {
    const host = location.hostname.toLowerCase();
    if (host === "youtu.be" || host === "youtube.com" || host.endsWith(".youtube.com")) {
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
        selectors: ['[data-video-id]'],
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
  }

  function buildControl({ getUrl, getImages, supportsSubtitles, compact }) {
    const host = document.createElement("omniget-media-button");
    const shadow = host.attachShadow({ mode: "closed" });
    const style = document.createElement("style");
    style.textContent = `
      .wrap { position: relative; display: inline-flex; align-items: center; gap: 2px; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }
      .main-btn, .menu-btn {
        display: inline-flex; align-items: center; gap: 5px;
        border: 1px solid rgba(255,255,255,0.18);
        background: rgba(20,20,22,0.88);
        color: #fff;
        font: 600 ${compact ? "12px" : "12px"}/1 inherit;
        cursor: pointer;
        backdrop-filter: blur(8px);
        transition: background 120ms ease, transform 120ms ease;
      }
      .main-btn { padding: 6px 10px; border-radius: 999px 0 0 999px; }
      .menu-btn { padding: 6px 7px; border-radius: 0 999px 999px 0; border-left: 0; }
      .main-btn:hover, .menu-btn:hover { background: #F04E23; border-color: #F04E23; }
      .main-btn.sent { background: #22c55e; border-color: #22c55e; }
      .main-btn.done { background: rgba(34,197,94,0.22); border-color: rgba(34,197,94,0.65); color: #86efac; }
      .main-btn.busy { opacity: 0.7; }
      svg { width: 13px; height: 13px; flex-shrink: 0; }
      .popover {
        position: absolute; top: calc(100% + 6px); right: 0; min-width: 176px;
        background: rgba(20,20,24,0.96); color: #f3f4f6;
        border: 1px solid rgba(255,255,255,0.14); border-radius: 10px;
        padding: 4px; box-shadow: 0 12px 28px rgba(0,0,0,0.45);
        display: none; flex-direction: column; gap: 2px; z-index: 2147483647;
      }
      .popover.open { display: flex; }
      .item {
        display: flex; align-items: center; gap: 8px; width: 100%;
        padding: 7px 9px; border: 0; border-radius: 7px;
        background: transparent; color: #f3f4f6; font: 500 12px/1.2 inherit;
        text-align: left; cursor: pointer;
      }
      .item:hover { background: rgba(255,255,255,0.1); }
    `;

    const wrap = document.createElement("div");
    wrap.className = "wrap";

    const mainBtn = document.createElement("button");
    mainBtn.type = "button";
    mainBtn.className = "main-btn";
    mainBtn.innerHTML = `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 3v10M6 9.5L10 13l4-3.5M4 16h12"/></svg><span>OmniGet</span>`;
    const labelEl = mainBtn.querySelector("span");

    const menuBtn = document.createElement("button");
    menuBtn.type = "button";
    menuBtn.className = "menu-btn";
    menuBtn.setAttribute("aria-label", "More OmniGet options");
    menuBtn.innerHTML = `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M6 8l4 4 4-4"/></svg>`;

    const popover = document.createElement("div");
    popover.className = "popover";

    function addMenuItem(text, onClick) {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "item";
      b.textContent = text;
      b.addEventListener("click", (e) => {
        e.preventDefault();
        e.stopPropagation();
        popover.classList.remove("open");
        onClick();
      });
      popover.appendChild(b);
    }

    addMenuItem("Download Best Video", () => {
      const url = getUrl();
      sendAction(
        { type: "sendToOmniGet", url, referer: location.href, title: document.title || "" },
        mainBtn,
        labelEl,
        "OmniGet"
      );
    });
    addMenuItem("Download Audio Only", () => {
      const url = getUrl();
      sendAction(
        { type: "sendToOmniGet", url, referer: location.href, title: document.title || "", downloadMode: "audio" },
        mainBtn,
        labelEl,
        "OmniGet"
      );
    });
    if (supportsSubtitles) {
      addMenuItem("Download Subtitles (.srt)", () => {
        const url = getUrl();
        sendAction(
          { type: "downloadSubtitles", url, referer: location.href, title: document.title || "" },
          mainBtn,
          labelEl,
          "OmniGet"
        );
      });
    }
    addMenuItem("Send to AI (transcript + frames)", () => {
      const url = getUrl();
      sendAction(
        { type: "shareVideoToAi", url, referer: location.href, title: document.title || "" },
        mainBtn,
        labelEl,
        "OmniGet"
      );
    });
    if (typeof getImages === "function") {
      addMenuItem("Download Original Images", () => {
        const imgs = getImages();
        if (!imgs.length) return;
        sendAction(
          { type: "sendImageBatch", urls: imgs, referer: location.href, title: document.title || "" },
          mainBtn,
          labelEl,
          "OmniGet"
        );
      });
    }

    mainBtn.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      const url = getUrl();
      sendAction(
        { type: "sendToOmniGet", url, referer: location.href, title: document.title || "" },
        mainBtn,
        labelEl,
        "OmniGet"
      );
    });

    menuBtn.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      popover.classList.toggle("open");
    });

    document.addEventListener("click", () => popover.classList.remove("open"));
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && popover.classList.contains("open")) {
        e.stopPropagation();
        popover.classList.remove("open");
      }
    }, true);

    const initialUrl = getUrl();
    checkDownloaded(initialUrl, (isDone) => {
      if (isDone) {
        mainBtn.classList.add("done");
        labelEl.textContent = "Saved";
      }
    });

    wrap.append(mainBtn, menuBtn, popover);
    shadow.append(style, wrap);
    return host;
  }

  function injectNativeButtons() {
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
        const host = buildControl({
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

  function positionHost(video, host) {
    const rect = video.getBoundingClientRect();
    if (rect.width < MIN_W || rect.height < MIN_H || rect.bottom < 0 || rect.top > window.innerHeight) {
      host.style.display = "none";
      return;
    }
    host.style.top = `${Math.max(8, Math.round(rect.top + 10))}px`;
    host.style.left = `${Math.max(8, Math.round(rect.right - 134))}px`;
    host.style.display = "block";
  }

  function attachVideoOverlay(video) {
    if (hosts.has(video)) return;
    const host = buildControl({
      getUrl: () =>
        video.currentSrc && /^https?:\/\//i.test(video.currentSrc) ? video.currentSrc : location.href,
      getImages: null,
      supportsSubtitles: true,
      compact: false,
    });
    host.style.position = "fixed";
    host.style.zIndex = "2147483646";
    host.style.pointerEvents = "auto";
    host.style.display = "none";
    document.documentElement.appendChild(host);
    hosts.set(video, host);
    let hideTimer = null;

    const show = () => {
      clearTimeout(hideTimer);
      positionHost(video, host);
    };
    const scheduleHide = () => {
      clearTimeout(hideTimer);
      hideTimer = setTimeout(() => { host.style.display = "none"; }, 1400);
    };

    video.addEventListener("mouseenter", show, { passive: true });
    video.addEventListener("mousemove", show, { passive: true });
    video.addEventListener("mouseleave", scheduleHide, { passive: true });
    host.addEventListener("mouseenter", () => clearTimeout(hideTimer), { passive: true });
    host.addEventListener("mouseleave", scheduleHide, { passive: true });
  }

  function scan() {
    const hasNative = injectNativeButtons();
    if (!hasNative) {
      for (const v of document.querySelectorAll("video")) attachVideoOverlay(v);
    }
  }

  scan();
  const observer = new MutationObserver(scan);
  observer.observe(document.documentElement, { childList: true, subtree: true });

  window.addEventListener(
    "keydown",
    (e) => {
      if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) {
        const mod = e.altKey ? "alt" : e.ctrlKey ? "ctrl" : e.metaKey ? "meta" : "shift";
        try {
          chrome.runtime.sendMessage({ type: "bypassModifierPressed", modifier: mod });
        } catch {}
      }
    },
    { passive: true }
  );
})();
