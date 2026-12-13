(() => {
  if (window.__omnigetLinkGuardLoaded) return;
  window.__omnigetLinkGuardLoaded = true;

  const STORAGE_KEY = "omniget_download_takeover";
  let bypassModifier = "alt";
  let takeoverEnabled = false;
  let interceptMagnet = false;
  let allowNativeMagnet = false;

  function applyConfig(raw) {
    if (!raw || typeof raw !== "object") return;
    takeoverEnabled = raw.enabled === true;
    interceptMagnet = raw.interceptMagnet === true;
    if (["alt", "ctrl", "shift", "meta", "none"].includes(raw.bypassModifier)) {
      bypassModifier = raw.bypassModifier;
    }
  }

  try {
    chrome.storage?.local?.get?.(STORAGE_KEY, (data) => applyConfig(data?.[STORAGE_KEY]));
    chrome.storage?.onChanged?.addListener?.((changes, area) => {
      if (area === "local" && changes[STORAGE_KEY]) {
        applyConfig(changes[STORAGE_KEY].newValue);
      }
    });
  } catch {}

  function matchesBypassModifier(event) {
    if (!takeoverEnabled || bypassModifier === "none") return false;
    switch (bypassModifier) {
      case "alt": return Boolean(event.altKey && !event.ctrlKey && !event.metaKey);
      case "ctrl": return Boolean(event.ctrlKey && !event.altKey && !event.metaKey);
      case "shift": return Boolean(event.shiftKey && !event.altKey && !event.ctrlKey && !event.metaKey);
      case "meta": return Boolean(event.metaKey && !event.altKey && !event.ctrlKey);
      default: return false;
    }
  }

  function findAnchor(event) {
    if (typeof event.composedPath === "function") {
      for (const node of event.composedPath()) {
        if (node && node.tagName === "A" && node.href) return node;
      }
    }
    const target = event.target;
    if (target && typeof target.closest === "function") {
      return target.closest("a[href]");
    }
    return null;
  }

  function notifyBypassUrl(url) {
    try {
      chrome.runtime.sendMessage({ type: "bypassUrl", url });
    } catch {}
  }

  document.addEventListener(
    "pointerdown",
    (event) => {
      if (!event.isTrusted || event.button !== 0) return;
      if (!matchesBypassModifier(event)) return;
      const anchor = findAnchor(event);
      if (anchor && /^https?:\/\//i.test(anchor.href)) {
        notifyBypassUrl(anchor.href);
      } else {
        try {
          chrome.runtime.sendMessage({ type: "bypassModifierPressed", modifier: bypassModifier });
        } catch {}
      }
    },
    true
  );

  document.addEventListener(
    "click",
    (event) => {
      if (!event.isTrusted || event.button !== 0) return;
      const anchor = findAnchor(event);
      if (!anchor || !anchor.href) return;

      // WHY: Chromium treats Alt+click as "Save Link As", saving Turnstile challenge HTML instead of following the redirect.
      if (matchesBypassModifier(event) && /^https?:\/\//i.test(anchor.href)) {
        notifyBypassUrl(anchor.href);
        if (bypassModifier === "alt") {
          event.preventDefault();
          event.stopPropagation();
          const target = (anchor.getAttribute("target") || "").toLowerCase();
          if (target === "_blank") {
            window.open(anchor.href, "_blank", "noopener");
          } else {
            window.location.assign(anchor.href);
          }
        }
        return;
      }

      if (
        interceptMagnet &&
        !allowNativeMagnet &&
        !event.altKey &&
        !event.ctrlKey &&
        !event.metaKey &&
        !event.shiftKey &&
        /^magnet:\?/i.test(anchor.href)
      ) {
        event.preventDefault();
        event.stopPropagation();
        const magnetUrl = anchor.href;
        try {
          chrome.runtime.sendMessage(
            {
              type: "handleMagnetClick",
              url: magnetUrl,
              referer: location.href,
              title: document.title || "",
            },
            (res) => {
              if (!res?.ok) {
                allowNativeMagnet = true;
                window.location.href = magnetUrl;
                setTimeout(() => { allowNativeMagnet = false; }, 100);
              }
            }
          );
        } catch {
          allowNativeMagnet = true;
          window.location.href = magnetUrl;
          setTimeout(() => { allowNativeMagnet = false; }, 100);
        }
      }
    },
    true
  );
})();
