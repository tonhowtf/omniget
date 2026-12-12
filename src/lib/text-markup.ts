const MARKUP = /<!--[\s\S]*?(?:-->|$)|<(\/?)([a-z][\w:.-]*)(?:\s(?:"[^"]*"|'[^']*'|[^<>"'])*)?\/?>|<\d+(?::\d+)+[.,]\d+>/gi;

export function readMarkup(
  source: string,
  text: (value: string) => string,
  tag: (name: string, closing: boolean) => string,
): string {
  let hidden = "";
  let start = 0;
  let out = "";
  for (const match of source.matchAll(MARKUP)) {
    if (!hidden) out += text(source.slice(start, match.index));
    start = match.index + match[0].length;
    const name = match[2]?.toLowerCase();
    if (!name) continue;
    const closing = match[1] === "/";
    if (hidden) {
      if (closing && name === hidden) hidden = "";
    } else if (name === "script" || name === "style") {
      if (!closing) hidden = name;
    } else {
      out += tag(name, closing);
    }
  }
  return hidden ? out : out + text(source.slice(start));
}

const ENTITIES: Record<string, string> = {
  amp: "&", lt: "<", gt: ">", nbsp: " ", quot: '"', apos: "'", "#39": "'", "#039": "'",
};

export function markupText(source: string): string {
  return readMarkup(
    source,
    (part) => part.replace(/&(amp|lt|gt|nbsp|quot|apos|#0?39);/g, (_, key: string) => ENTITIES[key]),
    (name, closing) => name === "br" && !closing ? "\n" : "",
  );
}
