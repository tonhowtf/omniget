// @ts-nocheck
const KEY_CALL = /\$t\(\s*["']([A-Za-z0-9_.-]+)["']/g;
const HARDCODED_TEXT = />\s*([A-ZÀ-Ý][a-zà-ÿ]+(?:[ ,'’-]+[a-zà-ÿ]+){1,}[.!?…]?)\s*</g;
const HARDCODED_ATTR = /\b(?:placeholder|title|aria-label)="([A-ZÀ-Ý][a-zà-ÿ]+(?: [a-zà-ÿ]+)+[.!?…]?)"/g;
const SKIP_BLOCK = /<(script|style|svg|pre|code)\b[^>]*>[\s\S]*?<\/\1\s*>/gi;

export function missingKeys(source, keys) {
  return [...source.matchAll(KEY_CALL)].map((m) => m[1]).filter((k) => !keys.has(k));
}

export function hardcodedStrings(svelte) {
  const text = [];
  const attrs = [];
  function scan(part) {
    for (const m of part.matchAll(HARDCODED_TEXT)) text.push(m[1]);
    for (const m of part.matchAll(HARDCODED_ATTR)) attrs.push(m[1]);
  }
  let start = 0;
  for (const match of svelte.matchAll(SKIP_BLOCK)) {
    scan(svelte.slice(start, match.index));
    start = match.index + match[0].length;
  }
  scan(svelte.slice(start));
  return text.concat(attrs);
}
