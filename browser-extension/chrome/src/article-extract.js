const NOISE_SELECTORS = "script, style, noscript, nav, footer, aside, header, form, [role='navigation'], [role='banner'], [aria-hidden='true']";

export function extractReadableMarkdown(doc = document, url = "") {
  const title = (doc.querySelector("h1")?.textContent || doc.title || "").trim();
  const root =
    doc.querySelector("article") ||
    doc.querySelector("main") ||
    doc.querySelector('[role="main"]') ||
    doc.body;
  if (!root) return title ? `# ${title}\n` : "";

  const clone = root.cloneNode(true);
  for (const el of clone.querySelectorAll(NOISE_SELECTORS)) {
    el.remove();
  }

  const lines = [];
  if (title) lines.push(`# ${title}`);
  if (url) lines.push(`> Source: ${url}`);
  lines.push("");

  const blocks = clone.querySelectorAll("h1, h2, h3, h4, p, li, pre, blockquote");
  const seen = new Set();
  for (const el of blocks) {
    const tag = el.tagName.toLowerCase();
    const raw = (el.textContent || "").replace(/\s+/g, " ").trim();
    if (!raw || raw.length < 2 || seen.has(raw)) continue;
    seen.add(raw);
    if (tag === "h1" && raw === title) continue;
    if (tag === "h2") lines.push(`## ${raw}\n`);
    else if (tag === "h3") lines.push(`### ${raw}\n`);
    else if (tag === "h4") lines.push(`#### ${raw}\n`);
    else if (tag === "li") lines.push(`- ${raw}`);
    else if (tag === "blockquote") lines.push(`> ${raw}\n`);
    else if (tag === "pre") lines.push(`\`\`\`\n${el.textContent?.trim() || raw}\n\`\`\`\n`);
    else lines.push(`${raw}\n`);
  }

  return lines.join("\n").replace(/\n{3,}/g, "\n\n").trim();
}
