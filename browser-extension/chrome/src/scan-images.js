export function scanImagesInDocument(doc = globalThis.document, win = globalThis.window, minSize = 100) {
  const seen = new Map();
  const baseHref = doc?.baseURI || win?.location?.href || "";

  const normalize = (raw) => {
    if (typeof raw !== "string") return null;
    const trimmed = raw.trim();
    if (!trimmed || trimmed.startsWith("data:") || trimmed.startsWith("blob:") || trimmed.startsWith("javascript:")) {
      return null;
    }
    try {
      const u = new URL(trimmed, baseHref);
      if (u.protocol !== "http:" && u.protocol !== "https:") return null;
      return u.href;
    } catch {
      return null;
    }
  };

  const add = (rawUrl, width = 0, height = 0, alt = "") => {
    const url = normalize(rawUrl);
    if (!url) return;
    if (width > 0 && height > 0 && Math.max(width, height) < minSize) return;
    const existing = seen.get(url);
    const area = width * height;
    if (!existing || area > existing.width * existing.height) {
      seen.set(url, { url, width, height, alt: (alt || "").slice(0, 80) });
    }
  };

  const parseSrcset = (srcset) => {
    if (typeof srcset !== "string" || !srcset.trim()) return [];
    const out = [];
    for (const part of srcset.split(",")) {
      const tokens = part.trim().split(/\s+/);
      if (tokens[0]) out.push(tokens[0]);
    }
    return out;
  };

  for (const img of doc.querySelectorAll("img")) {
    const w = img.naturalWidth || img.width || 0;
    const h = img.naturalHeight || img.height || 0;
    const alt = img.alt || "";
    add(img.currentSrc || img.src, w, h, alt);
    for (const cand of parseSrcset(img.srcset || "")) {
      add(cand, w, h, alt);
    }
  }

  for (const source of doc.querySelectorAll("picture source[srcset]")) {
    for (const cand of parseSrcset(source.getAttribute("srcset") || "")) {
      add(cand, 0, 0, "");
    }
  }

  const imgExtRx = /\.(?:jpe?g|png|webp|gif|avif|bmp|tiff?)(?:[?#]|$)/i;
  for (const a of doc.querySelectorAll("a[href]")) {
    const href = a.getAttribute("href") || "";
    if (imgExtRx.test(href)) {
      add(href, 0, 0, a.textContent?.trim() || "");
    }
  }

  if (typeof win?.getComputedStyle === "function") {
    const els = doc.querySelectorAll("[style*='background'], figure, header, section, div");
    let scanned = 0;
    for (const el of els) {
      if (scanned++ > 400) break;
      const bg = win.getComputedStyle(el)?.backgroundImage;
      if (!bg || bg === "none") continue;
      for (const m of bg.matchAll(/url\(["']?([^"')]+)["']?\)/gi)) {
        const rect = el.getBoundingClientRect?.();
        add(m[1], Math.round(rect?.width || 0), Math.round(rect?.height || 0), "");
      }
    }
  }

  return [...seen.values()].sort((a, b) => (b.width * b.height) - (a.width * a.height)).slice(0, 200);
}
