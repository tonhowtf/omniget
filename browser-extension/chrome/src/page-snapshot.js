export async function captureSingleFileHtml(doc = document, win = window) {
  const clone = doc.documentElement.cloneNode(true);

  for (const script of clone.querySelectorAll("script, noscript, iframe[src^='javascript:']")) {
    script.remove();
  }

  const inlineCss = [];
  for (const sheet of Array.from(doc.styleSheets || [])) {
    try {
      const rules = Array.from(sheet.cssRules || []).map((r) => r.cssText).join("\n");
      if (rules) inlineCss.push(rules);
    } catch {}
  }
  if (inlineCss.length > 0) {
    for (const link of clone.querySelectorAll('link[rel="stylesheet"]')) {
      link.remove();
    }
    const styleEl = doc.createElement("style");
    styleEl.setAttribute("data-omniget-inlined", "1");
    styleEl.textContent = inlineCss.join("\n");
    const head = clone.querySelector("head") || clone;
    head.appendChild(styleEl);
  }

  const origVideos = Array.from(doc.querySelectorAll("video"));
  const cloneVideos = Array.from(clone.querySelectorAll("video"));
  for (let i = 0; i < Math.min(origVideos.length, cloneVideos.length); i += 1) {
    const v = origVideos[i];
    const cv = cloneVideos[i];
    if (v.videoWidth > 0 && v.videoHeight > 0) {
      try {
        const canvas = doc.createElement("canvas");
        canvas.width = Math.min(v.videoWidth, 1280);
        canvas.height = Math.round((canvas.width / v.videoWidth) * v.videoHeight);
        const ctx = canvas.getContext("2d");
        ctx?.drawImage(v, 0, 0, canvas.width, canvas.height);
        const poster = canvas.toDataURL("image/jpeg", 0.82);
        const img = doc.createElement("img");
        img.src = poster;
        img.style.cssText = cv.getAttribute("style") || "max-width:100%;height:auto;display:block;";
        img.className = cv.className;
        cv.replaceWith(img);
      } catch {}
    }
  }

  const origCanvases = Array.from(doc.querySelectorAll("canvas"));
  const cloneCanvases = Array.from(clone.querySelectorAll("canvas"));
  for (let i = 0; i < Math.min(origCanvases.length, cloneCanvases.length); i += 1) {
    try {
      const dataUrl = origCanvases[i].toDataURL("image/png");
      const img = doc.createElement("img");
      img.src = dataUrl;
      img.className = cloneCanvases[i].className;
      cloneCanvases[i].replaceWith(img);
    } catch {}
  }

  const baseHref = win.location?.href || "";
  if (baseHref) {
    let base = clone.querySelector("base");
    if (!base) {
      base = doc.createElement("base");
      const head = clone.querySelector("head");
      if (head) head.prepend(base);
    }
    base.setAttribute("href", baseHref);
  }

  const meta = doc.createElement("meta");
  meta.setAttribute("name", "omniget-archived-url");
  meta.setAttribute("content", baseHref);
  clone.querySelector("head")?.appendChild(meta);

  return `<!DOCTYPE html>\n${clone.outerHTML}`;
}
