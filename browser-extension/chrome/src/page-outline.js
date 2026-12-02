export function extractPageOutline(doc = document, win = window) {
  const headings = Array.from(doc.querySelectorAll("h1, h2, h3")).slice(0, 40).map((el) => ({
    tag: el.tagName.toLowerCase(),
    text: (el.textContent || "").trim().slice(0, 140),
  }));

  const sections = Array.from(doc.querySelectorAll("header, nav, main, section, article, footer"))
    .slice(0, 30)
    .map((el) => {
      const rect = el.getBoundingClientRect?.() || { width: 0, height: 0, top: 0 };
      const cs = win.getComputedStyle?.(el);
      return {
        tag: el.tagName.toLowerCase(),
        id: el.id || null,
        top: Math.round(rect.top || 0),
        width: Math.round(rect.width || 0),
        height: Math.round(rect.height || 0),
        bg: cs?.backgroundColor || null,
        color: cs?.color || null,
        font: cs?.fontFamily || null,
      };
    });

  return {
    url: win.location?.href || "",
    title: doc.title || "",
    viewport: { width: win.innerWidth || 0, height: win.innerHeight || 0 },
    headings,
    sections,
  };
}
