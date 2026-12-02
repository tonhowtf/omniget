#!/usr/bin/env node

import { readFileSync, existsSync } from "node:fs";
import { readFile, readdir } from "node:fs/promises";
import { endianness } from "node:os";
import { basename, join, relative, dirname, extname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const IS_LE = endianness() === "LE";

function allocCodeMask(src) {
  const L = src.length;
  if (IS_LE) {
    const codeBuf = Buffer.from(src, "utf16le");
    const maskBuf = Buffer.from(codeBuf);
    return {
      codeBuf,
      maskBuf,
      code: new Uint16Array(codeBuf.buffer, codeBuf.byteOffset, L),
      mask: new Uint16Array(maskBuf.buffer, maskBuf.byteOffset, L),
    };
  }
  const code = new Uint16Array(L);
  const mask = new Uint16Array(L);
  for (let k = 0; k < L; k++) {
    const ch = src.charCodeAt(k);
    code[k] = ch;
    mask[k] = ch;
  }
  return { codeBuf: null, maskBuf: null, code, mask };
}

function finishCodeMask(cm) {
  if (cm.codeBuf) {
    return { code: cm.codeBuf.toString("utf16le"), mask: cm.maskBuf.toString("utf16le") };
  }
  return { code: codesToString(cm.code), mask: codesToString(cm.mask) };
}

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SKIP_DIRS = new Set([
  "node_modules",
  "target",
  ".svelte-kit",
  "build",
  ".git",
  "gen",
  "binaries",
  "__mocks__",
  "vendor",
  "fuzz",
  "dist-release",
]);

async function walk(dir, exts) {
  let entries;
  try {
    entries = await readdir(dir, { withFileTypes: true });
  } catch {
    return [];
  }
  const out = [];
  const subdirs = [];
  for (const e of entries) {
    if (SKIP_DIRS.has(e.name)) continue;
    const p = join(dir, e.name);
    if (e.isDirectory()) subdirs.push(walk(p, exts));
    else if (exts.includes(extname(e.name))) out.push(p);
  }
  if (subdirs.length) {
    for (const chunk of await Promise.all(subdirs)) {
      for (const p of chunk) out.push(p);
    }
  }
  return out;
}

const REGEX_PREV = new Set(["", "(", ",", "=", ":", "[", "!", "&", "|", "?", "{", "}", ";", "+", "-", "*", "%", "<", ">", "~", "^"]);
const REGEX_WORDS = new Set(["return", "typeof", "case", "do", "else", "in", "of", "new", "delete", "void", "throw", "yield", "await"]);

function isIdentChar(ch) {
  return (
    (ch >= 65 && ch <= 90) ||
    (ch >= 97 && ch <= 122) ||
    (ch >= 48 && ch <= 57) ||
    ch === 95 ||
    ch === 36
  );
}

function isAsciiAlpha(ch) {
  return (ch >= 65 && ch <= 90) || (ch >= 97 && ch <= 122);
}

function isSpace(ch) {
  return ch === 32 || ch === 9 || ch === 10 || ch === 13 || ch === 12 || ch === 11;
}

function codesToString(arr) {
  if (IS_LE) {
    return Buffer.from(arr.buffer, arr.byteOffset, arr.byteLength).toString("utf16le");
  }
  const len = arr.length;
  if (len <= 32768) return String.fromCharCode(...arr);
  const chunks = [];
  for (let i = 0; i < len; i += 32768) {
    chunks.push(String.fromCharCode(...arr.subarray(i, Math.min(i + 32768, len))));
  }
  return chunks.join("");
}

function lexJs(src, from, to, code, mask, stopAtClose = false, fillFromSrc = false) {
  const blank = (a, b, keepCode = false) => {
    for (let k = a; k < b; k++) {
      const ch = src.charCodeAt(k);
      if (ch === 10) {
        if (fillFromSrc) {
          code[k] = 10;
          mask[k] = 10;
        }
        continue;
      }
      mask[k] = 32;
      code[k] = keepCode ? ch : 32;
    }
  };
  const emitChar = (k) => {
    if (fillFromSrc) {
      const ch = src.charCodeAt(k);
      code[k] = ch;
      mask[k] = ch;
    }
  };
  const emitSpan = (a, b) => {
    if (!fillFromSrc) return;
    for (let k = a; k < b; k++) {
      const ch = src.charCodeAt(k);
      code[k] = ch;
      mask[k] = ch;
    }
  };

  let i = from;
  let depth = 0;
  const tpl = [];
  let prev = "";
  let prevWord = "";
  const scanTemplate = () => {
    while (i < to) {
      const c = src.charCodeAt(i);
      if (c === 92) {
        blank(i, Math.min(i + 2, to), true);
        i += 2;
        continue;
      }
      if (c === 96) {
        emitChar(i);
        i++;
        prev = "str";
        return;
      }
      if (c === 36 && src.charCodeAt(i + 1) === 123) {
        emitSpan(i, i + 2);
        tpl.push(depth);
        i += 2;
        prev = "{";
        return;
      }
      blank(i, i + 1, true);
      i++;
    }
  };
  while (i < to) {
    const c = src.charCodeAt(i);
    const n = i + 1 < to ? src.charCodeAt(i + 1) : 0;
    if (c === 47 && n === 47) {
      const e = src.indexOf("\n", i);
      const end = e < 0 || e > to ? to : e;
      blank(i, end);
      i = end;
      continue;
    }
    if (c === 47 && n === 42) {
      const e = src.indexOf("*/", i + 2);
      const end = e < 0 || e + 2 > to ? to : e + 2;
      blank(i, end);
      i = end;
      continue;
    }
    if (c === 34 || c === 39) {
      emitChar(i);
      let j = i + 1;
      while (j < to) {
        const cj = src.charCodeAt(j);
        if (cj === c || cj === 10) break;
        j += cj === 92 ? 2 : 1;
      }
      blank(i + 1, Math.min(j, to), true);
      if (j < to) emitChar(j);
      i = j + 1;
      prev = "str";
      prevWord = "";
      continue;
    }
    if (c === 96) {
      emitChar(i);
      i++;
      scanTemplate();
      prevWord = "";
      continue;
    }
    if (c === 47 && (REGEX_PREV.has(prev) || REGEX_WORDS.has(prevWord))) {
      emitChar(i);
      let j = i + 1;
      let cls = false;
      while (j < to && src.charCodeAt(j) !== 10) {
        const cj = src.charCodeAt(j);
        if (cj === 92) {
          j += 2;
          continue;
        }
        if (cj === 91) cls = true;
        else if (cj === 93) cls = false;
        else if (cj === 47 && !cls) break;
        j++;
      }
      blank(i + 1, Math.min(j, to), true);
      if (j < to) emitChar(j);
      i = j + 1;
      while (i < to && isAsciiAlpha(src.charCodeAt(i))) {
        emitChar(i);
        i++;
      }
      prev = "re";
      prevWord = "";
      continue;
    }
    if (c === 123) {
      emitChar(i);
      depth++;
      prev = "{";
      prevWord = "";
      i++;
      continue;
    }
    if (c === 125) {
      if (tpl.length && tpl[tpl.length - 1] === depth) {
        emitChar(i);
        tpl.pop();
        i++;
        scanTemplate();
        continue;
      }
      if (depth === 0 && stopAtClose) return i;
      emitChar(i);
      depth--;
      prev = "}";
      prevWord = "";
      i++;
      continue;
    }
    if (isIdentChar(c)) {
      let j = i;
      while (j < to && isIdentChar(src.charCodeAt(j))) j++;
      emitSpan(i, j);
      prevWord = src.slice(i, j);
      prev = "w";
      i = j;
      continue;
    }
    emitChar(i);
    if (!isSpace(c)) {
      prev = src[i];
      prevWord = "";
    }
    i++;
  }
  return to;
}

export function lexScript(src) {
  const cm = allocCodeMask(src);
  lexJs(src, 0, src.length, cm.code, cm.mask);
  return finishCodeMask(cm);
}

export function lexSvelte(src) {
  const L = src.length;
  const codeBuf = IS_LE ? Buffer.alloc(L * 2) : null;
  const maskBuf = IS_LE ? Buffer.alloc(L * 2) : null;
  const code = codeBuf ? new Uint16Array(codeBuf.buffer, codeBuf.byteOffset, L) : new Uint16Array(L);
  const mask = maskBuf ? new Uint16Array(maskBuf.buffer, maskBuf.byteOffset, L) : new Uint16Array(L);
  code.fill(32);
  mask.fill(32);
  let nl = src.indexOf("\n");
  while (nl >= 0) {
    code[nl] = 10;
    mask[nl] = 10;
    nl = src.indexOf("\n", nl + 1);
  }
  const tok = /<!--|<(?:script|style)\b[^>]*>|\{/gi;
  let m;
  while ((m = tok.exec(src))) {
    const i = m.index;
    const hit = m[0];
    if (hit === "<!--") {
      const e = src.indexOf("-->", i + 4);
      tok.lastIndex = e < 0 ? L : e + 3;
    } else if (hit === "{") {
      if (src.charCodeAt(i + 1) === 47) {
        const e = src.indexOf("}", i + 2);
        tok.lastIndex = e < 0 ? L : e + 1;
      } else {
        const end = lexJs(src, i + 1, L, code, mask, true, true);
        tok.lastIndex = end + 1;
      }
    } else {
      const isScript = hit.slice(1, 7).toLowerCase() === "script";
      const closeTag = isScript ? /<\/script\s*>/gi : /<\/style\s*>/gi;
      closeTag.lastIndex = i + hit.length;
      const close = closeTag.exec(src)?.index ?? -1;
      const bodyStart = i + hit.length;
      const bodyEnd = close < 0 ? L : close;
      if (isScript) {
        if (codeBuf) {
          codeBuf.write(src.slice(bodyStart, bodyEnd), bodyStart * 2, "utf16le");
          codeBuf.copy(maskBuf, bodyStart * 2, bodyStart * 2, bodyEnd * 2);
        } else {
          for (let k = bodyStart; k < bodyEnd; k++) {
            const ch = src.charCodeAt(k);
            code[k] = ch;
            mask[k] = ch;
          }
        }
        lexJs(src, bodyStart, bodyEnd, code, mask);
      }
      tok.lastIndex = bodyEnd;
    }
  }
  if (codeBuf) {
    return { code: codeBuf.toString("utf16le"), mask: maskBuf.toString("utf16le") };
  }
  return { code: codesToString(code), mask: codesToString(mask) };
}

export function lexRust(src) {
  const L = src.length;
  const cm = allocCodeMask(src);
  const { code, mask } = cm;
  const blank = (a, b, keepCode = false) => {
    for (let k = a; k < b; k++) {
      if (src.charCodeAt(k) === 10) continue;
      mask[k] = 32;
      if (!keepCode) code[k] = 32;
    }
  };
  const tok = /\/\/|\/\*|"|'|(?<![A-Za-z0-9_])b?r#*"/g;
  let m;
  while ((m = tok.exec(src))) {
    const i = m.index;
    const hit = m[0];
    if (hit === "//") {
      const e = src.indexOf("\n", i + 2);
      const end = e < 0 ? L : e;
      blank(i, end);
      tok.lastIndex = end;
    } else if (hit === "/*") {
      let d = 1;
      let j = i + 2;
      while (j < L && d > 0) {
        const cj = src.charCodeAt(j);
        const nj = j + 1 < L ? src.charCodeAt(j + 1) : 0;
        if (cj === 47 && nj === 42) {
          d++;
          j += 2;
        } else if (cj === 42 && nj === 47) {
          d--;
          j += 2;
        } else j++;
      }
      blank(i, j);
      tok.lastIndex = j;
    } else if (hit === '"') {
      let j = i + 1;
      while (j < L) {
        const cj = src.charCodeAt(j);
        if (cj === 34) break;
        j += cj === 92 ? 2 : 1;
      }
      blank(i + 1, j, true);
      tok.lastIndex = j + 1;
    } else if (hit === "'") {
      const ch = /^'(\\u\{[0-9a-fA-F]+\}|\\x[0-9a-fA-F]{2}|\\.|[^\\'])'/u.exec(src.slice(i, i + 12));
      if (ch) {
        blank(i + 1, i + ch[0].length - 1, true);
        tok.lastIndex = i + ch[0].length;
      }
    } else {
      const quotePos = i + hit.length - 1;
      const hashes = quotePos - i - (hit.charCodeAt(0) === 98 ? 2 : 1);
      const bodyStart = quotePos + 1;
      const closing = hashes === 0 ? '"' : '"' + "#".repeat(hashes);
      const e = src.indexOf(closing, bodyStart);
      const end = e < 0 ? L : e;
      blank(bodyStart, end, true);
      tok.lastIndex = end + 1 + hashes;
    }
  }
  return finishCodeMask(cm);
}

const OPEN = { "(": ")", "[": "]", "{": "}" };
const CLOSE = new Set([")", "]", "}"]);

function skipGeneric(mask, i) {
  let d = 0;
  let inner = 0;
  for (let j = i; j < mask.length && j < i + 4000; j++) {
    const c = mask[j];
    if (OPEN[c]) inner++;
    else if (CLOSE.has(c)) {
      inner--;
      if (inner < 0) return -1;
    } else if (inner === 0 && c === "<") d++;
    else if (inner === 0 && c === ">" && mask[j - 1] !== "=") {
      d--;
      if (d === 0) return j + 1;
    } else if (inner === 0 && c === ";") return -1;
  }
  return -1;
}

function splitArgs(mask, open) {
  const args = [];
  let d = 0;
  let start = open + 1;
  for (let j = open; j < mask.length; j++) {
    const c = mask[j];
    if (OPEN[c]) d++;
    else if (CLOSE.has(c)) {
      d--;
      if (d === 0) {
        if (mask.slice(start, j).trim()) args.push([start, j]);
        return { args, end: j };
      }
    } else if (c === "," && d === 1) {
      args.push([start, j]);
      start = j + 1;
    }
  }
  return { args, end: mask.length };
}

function matchBrace(mask, open) {
  let d = 0;
  for (let j = open; j < mask.length; j++) {
    if (OPEN[mask[j]]) d++;
    else if (CLOSE.has(mask[j])) {
      d--;
      if (d === 0) return j;
    }
  }
  return mask.length;
}

function buildLineIndex(text) {
  const lines = [];
  let p = text.indexOf("\n");
  while (p >= 0) {
    lines.push(p);
    p = text.indexOf("\n", p + 1);
  }
  return lines;
}

function lineOfIndexed(entry, index) {
  entry.lines ??= buildLineIndex(entry.src);
  const lines = entry.lines;
  let lo = 0;
  let hi = lines.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (lines[mid] < index) lo = mid + 1;
    else hi = mid;
  }
  return lo + 1;
}

export async function runIpcCheck(rootDir = ROOT) {
  const rel = (p) => relative(rootDir, p).split("\\").join("/");
  const libPath = join(rootDir, "src-tauri", "src", "handlers.rs");
  const [rawFront, rawRust, libSrc] = await Promise.all([
    walk(join(rootDir, "src"), [".ts", ".js", ".mjs", ".svelte"]),
    walk(join(rootDir, "src-tauri"), [".rs"]),
    readFile(libPath, "utf8"),
  ]);
  const frontFiles = rawFront.filter(
    (f) => !/\.(test|spec)\.(ts|js|mjs)$/.test(f) && !f.endsWith(".d.ts"),
  );
  const rustFiles = rawRust.filter((f) => !/[\\/](tests|benches)[\\/]/.test(rel(f)));

  const [frontSources, rustSources] = await Promise.all([
    Promise.all(frontFiles.map((abs) => readFile(abs, "utf8"))),
    Promise.all(rustFiles.map((abs) => readFile(abs, "utf8"))),
  ]);

  const files = new Map();
  for (let i = 0; i < frontFiles.length; i++) {
    const abs = frontFiles[i];
    const src = frontSources[i];
    const entry = {
      abs,
      path: rel(abs),
      src,
      _lexed: null,
      lines: null,
      get code() {
        this._lexed ??= this.abs.endsWith(".svelte") ? lexSvelte(this.src) : lexScript(this.src);
        return this._lexed.code;
      },
      get mask() {
        this._lexed ??= this.abs.endsWith(".svelte") ? lexSvelte(this.src) : lexScript(this.src);
        return this._lexed.mask;
      },
    };
    files.set(abs, entry);
  }

  function resolveModule(fromAbs, spec) {
    let base;
    if (spec.startsWith("$lib/")) base = join(rootDir, "src", "lib", spec.slice(5));
    else if (spec === "$lib") base = join(rootDir, "src", "lib");
    else if (spec.startsWith("#components/")) base = join(rootDir, "src", "components", spec.slice(12));
    else if (spec.startsWith(".")) base = resolve(dirname(fromAbs), spec);
    else return null;
    const cands = [
      base,
      `${base}.ts`,
      `${base}.js`,
      `${base}.svelte.ts`,
      `${base}.svelte`,
      join(base, "index.ts"),
      join(base, "index.js"),
    ];
    if (base.endsWith(".js")) cands.push(base.replace(/\.js$/, ".ts"));
    return cands.find((c) => files.has(c)) ?? null;
  }

  function parseImports(f) {
    const out = new Map();
    const re = /\bimport\s+(?:type\s+)?\{([^}]*)\}\s*from\s*(["'])([^"']+)\2/g;
    let m;
    while ((m = re.exec(f.code))) {
      const target = resolveModule(f.abs, m[3]);
      for (const part of m[1].split(",")) {
        const p = part.trim().replace(/^type\s+/, "");
        if (!p) continue;
        const [orig, local] = p.split(/\s+as\s+/).map((s) => s.trim());
        out.set(local ?? orig, { file: target, name: orig, spec: m[3] });
      }
    }
    return out;
  }

  function importers(target, name) {
    const base = basename(target.abs);
    const stem = base.replace(/\.(?:svelte\.)?[cm]?[tj]s$|\.svelte$/, "");
    const stemRe =
      stem !== "index"
        ? new RegExp(`["'][^"'\\n]*/${stem.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}(?:\\.(?:svelte\\.)?[cm]?[tj]s|\\.svelte)?["']`)
        : null;
    const out = [];
    for (const f of files.values()) {
      if (!f.src.includes(name) || !f.src.includes("import")) continue;
      if (stemRe && !stemRe.test(f.src)) continue;
      f.imports ??= parseImports(f);
      for (const [local, imp] of f.imports) {
        if (imp.file === target.abs && imp.name === name) out.push({ f, local });
      }
    }
    return out;
  }

  function stringValue(text) {
    const t = text.trim();
    const m = /^(["'])([^"'\\\n]*)\1$/.exec(t);
    if (m) return { exact: m[2] };
    const tm = /^`([^`]*)`$/.exec(t);
    if (tm) {
      const k = tm[1].indexOf("${");
      if (k < 0) return { exact: tm[1] };
      return { prefix: tm[1].slice(0, k) };
    }
    return null;
  }

  function findConst(f, name) {
    const re = new RegExp(`(?<![\\w$.])(?:const|let|var)\\s+${name}\\s*(?::[^=]+)?=\\s*`, "g");
    let m;
    while ((m = re.exec(f.mask))) {
      const start = m.index + m[0].length;
      const endM = /[;\n]/.exec(f.mask.slice(start));
      const end = endM ? start + endM.index : f.mask.length;
      const text = f.code.slice(start, end).replace(/\s+as\s+const\s*$/, "");
      const v = stringValue(text);
      if (v) return v;
    }
    return null;
  }

  function findObjectKey(f, obj, key) {
    const re = new RegExp(`(?<![\\w$.])(?:const|let|var)\\s+${obj}\\s*(?::[^=]+)?=\\s*\\{`, "g");
    const m = re.exec(f.mask);
    if (!m) return null;
    const open = m.index + m[0].length - 1;
    const close = matchBrace(f.mask, open);
    const body = f.mask.slice(open + 1, close);
    const km = new RegExp(`(?:^|[,{\\s])["']?${key}["']?\\s*:\\s*`).exec(body);
    if (!km) return null;
    const start = open + 1 + km.index + km[0].length;
    let d = 0;
    let end = start;
    for (; end < close; end++) {
      const c = f.mask[end];
      if (OPEN[c]) d++;
      else if (CLOSE.has(c)) d--;
      else if ((c === "," || c === "\n") && d === 0) break;
    }
    return stringValue(f.code.slice(start, end).replace(/\s+as\s+const\s*$/, ""));
  }

  function parseFunctions(f) {
    if (f.functions) return f.functions;
    const out = [];
    const mask = f.mask;
    const heads = [
      /\bfunction\s*\*?\s*([A-Za-z_$][\w$]*)?\s*(?=[<(])/g,
      /([A-Za-z_$][\w$]*)\s*[:=]\s*(?:async\s*)?(?=[<(])/g,
      /(?:^|[\s,{;])([A-Za-z_$][\w$]*)\s*(?=[<(])/g,
    ];
    const KEYWORDS = new Set(["if", "for", "while", "switch", "catch", "function", "return", "await", "typeof", "new", "import", "super", "with"]);
    for (const re of heads) {
      re.lastIndex = 0;
      let m;
      while ((m = re.exec(mask))) {
        const name = m[1] ?? "";
        if (KEYWORDS.has(name)) continue;
        let j = m.index + m[0].length;
        if (mask[j] === "<") {
          j = skipGeneric(mask, j);
          if (j < 0) continue;
          while (j < mask.length && isSpace(mask.charCodeAt(j))) j++;
        }
        if (mask[j] !== "(") continue;
        const close = matchBrace(mask, j);
        let k = close + 1;
        while (k < mask.length && isSpace(mask.charCodeAt(k))) k++;
        if (mask[k] === ":") {
          let d = 0;
          for (k = k + 1; k < mask.length; k++) {
            const c = mask[k];
            if (c === "<" || c === "(" || c === "[") d++;
            else if ((c === ">" && mask[k - 1] !== "=") || c === ")" || c === "]") d--;
            else if (c === "{" && d === 0 && /[\s)>\]]/.test(mask[k - 1])) {
              let b = k - 1;
              while (b >= 0 && isSpace(mask.charCodeAt(b))) b--;
              const before = b >= 0 ? mask[b] : "";
              if (!"|&<,:".includes(before)) break;
              k = matchBrace(mask, k);
            } else if (c === "{" && d === 0) k = matchBrace(mask, k);
            else if (c === "=" && mask[k + 1] === ">" && d === 0) break;
            else if (c === ";" && d === 0) break;
          }
        }
        let bodyStart;
        let bodyEnd;
        const isArrow = mask[k] === "=" && mask[k + 1] === ">";
        if (isArrow) {
          k += 2;
          while (k < mask.length && isSpace(mask.charCodeAt(k))) k++;
        }
        if (mask[k] === "{") {
          bodyStart = k;
          bodyEnd = matchBrace(mask, k);
        } else if (isArrow) {
          bodyStart = k;
          let d = 0;
          for (bodyEnd = k; bodyEnd < mask.length; bodyEnd++) {
            const c = mask[bodyEnd];
            if (OPEN[c]) d++;
            else if (CLOSE.has(c)) {
              if (d === 0) break;
              d--;
            } else if ((c === ";" || c === ",") && d === 0) break;
          }
        } else continue;
        const { args } = splitArgs(mask, j);
        const params = args.map(([a, b]) => {
          const p = f.code.slice(a, b).trim().replace(/^\.\.\./, "");
          const pm = /^([A-Za-z_$][\w$]*)/.exec(p);
          return pm ? pm[1] : null;
        });
        out.push({ name, params, start: m.index, bodyStart, bodyEnd, method: re === heads[2] });
      }
    }
    f.functions = out;
    return out;
  }

  function enclosingWithParam(f, pos, ident) {
    let best = null;
    for (const fn of parseFunctions(f)) {
      if (pos <= fn.bodyStart || pos > fn.bodyEnd) continue;
      const idx = fn.params.indexOf(ident);
      if (idx < 0 || !fn.name) continue;
      if (!best || fn.bodyStart > best.bodyStart) best = { ...fn, index: idx };
    }
    return best;
  }

  function propertyLiterals(f, key) {
    const out = [];
    const re = new RegExp(`(?<![\\w$.])${key}\\s*:\\s*(?=["'\`])`, "g");
    let m;
    while ((m = re.exec(f.mask))) {
      const start = m.index + m[0].length;
      const q = f.mask[start];
      const end = f.mask.indexOf(q, start + 1);
      const v = stringValue(f.code.slice(start, end + 1));
      if (v?.exact && /^[a-z][a-z0-9_]*$/.test(v.exact)) out.push(v);
    }
    return out;
  }

  function forOfBinding(f, pos, ident) {
    const mask = f.mask;
    const re = /\bfor\s*\(\s*(?:const|let|var)\s+/g;
    let best = null;
    let m;
    while ((m = re.exec(mask)) && m.index < pos) {
      const open = mask.indexOf("(", m.index);
      const close = matchBrace(mask, open);
      let k = m.index + m[0].length;
      let slot = -1;
      let afterBinding;
      if (mask[k] === "[") {
        const pat = splitArgs(mask, k);
        slot = pat.args.findIndex(([x, y]) => f.code.slice(x, y).trim() === ident);
        if (slot < 0) continue;
        afterBinding = pat.end + 1;
      } else {
        const id = /^([A-Za-z_$][\w$]*)/.exec(mask.slice(k, k + 128));
        if (!id || id[1] !== ident) continue;
        afterBinding = k + id[1].length;
      }
      const of = /^\s*of\s*/.exec(mask.slice(afterBinding, afterBinding + 32));
      if (!of) continue;
      const iterStart = afterBinding + of[0].length;
      if (mask[iterStart] !== "[") continue;
      let bodyStart = close + 1;
      while (bodyStart < mask.length && isSpace(mask.charCodeAt(bodyStart))) bodyStart++;
      const bodyEnd = mask[bodyStart] === "{" ? matchBrace(mask, bodyStart) : mask.indexOf(";", bodyStart);
      if (pos < bodyStart || pos > bodyEnd) continue;
      const arr = splitArgs(mask, iterStart);
      const names = [];
      for (const [x, y] of arr.args) {
        let text = f.code.slice(x, y).trim();
        if (slot >= 0) {
          const s0 = x + f.code.slice(x, y).indexOf("[");
          if (mask[s0] !== "[") return null;
          const inner = splitArgs(mask, s0).args[slot];
          if (!inner) return null;
          text = f.code.slice(inner[0], inner[1]);
        }
        const v = stringValue(text);
        if (!v) return null;
        names.push(v);
      }
      if (!best || m.index > best.at) best = { at: m.index, names };
    }
    return best ? { names: best.names, dynamic: null } : null;
  }

  function lookup(f, name, finder) {
    const local = finder(f, name);
    if (local) return local;
    f.imports ??= parseImports(f);
    const imp = f.imports.get(name);
    if (imp?.file) return finder(files.get(imp.file), imp.name);
    return null;
  }

  function resolveExpr(f, a, b, depth = 0) {
    const text = f.code.slice(a, b).trim();
    const maskText = f.mask.slice(a, b);
    const lit = stringValue(text.replace(/\s+as\s+[\w$.<>[\]| ]+$/, ""));
    if (lit) return { names: [lit], dynamic: null };
    let d = 0;
    let q = -1;
    let colon = -1;
    for (let k = 0; k < maskText.length; k++) {
      const c = maskText[k];
      if (OPEN[c]) d++;
      else if (CLOSE.has(c)) d--;
      else if (d === 0 && c === "?" && maskText[k + 1] !== "?" && maskText[k + 1] !== "." && maskText[k - 1] !== "?") {
        if (q < 0) q = k;
      } else if (d === 0 && c === ":" && q >= 0 && colon < 0) colon = k;
    }
    if (q >= 0 && colon > q) {
      const l = resolveExpr(f, a + q + 1, a + colon, depth);
      const r = resolveExpr(f, a + colon + 1, b, depth);
      return { names: [...l.names, ...r.names], dynamic: l.dynamic ?? r.dynamic };
    }
    const bare = text.replace(/^\(+|\)+$/g, "").trim();
    const member = /^([A-Za-z_$][\w$]*)\.([A-Za-z_$][\w$]*)$/.exec(bare);
    if (member) {
      const v = lookup(f, member[1], (file, name) => findObjectKey(file, name, member[2]));
      if (v) return { names: [v], dynamic: null };
      const swept = propertyLiterals(f, member[2]);
      if (swept.length) return { names: swept, dynamic: null };
      return { names: [], dynamic: bare };
    }
    const ident = /^([A-Za-z_$][\w$]*)$/.exec(bare);
    if (ident) {
      const loop = forOfBinding(f, a, ident[1]);
      if (loop) return loop;
      const fn = enclosingWithParam(f, a, ident[1]);
      if (fn && depth < 6) return { names: [], dynamic: null, wrapper: { file: f, fn } };
      const v = lookup(f, ident[1], (file, name) => findConst(file, name));
      if (v) return { names: [v], dynamic: null };
    }
    return { names: [], dynamic: bare.replace(/\s+/g, " ") };
  }

  function defaultImport(f, name) {
    const re = new RegExp(`\\bimport\\s+${name}\\s+from\\s*(["'])([^"']+)\\1`);
    const m = re.exec(f.code);
    return m ? resolveModule(f.abs, m[2]) : null;
  }

  function propForwards(f, fnName) {
    if (!f.abs.endsWith(".svelte")) return [];
    const out = [];
    const re = new RegExp(`(?:([A-Za-z_$][\\w$]*)\\s*=\\s*)?\\{\\s*${fnName}\\s*\\}`, "g");
    let m;
    while ((m = re.exec(f.src))) {
      const tagStart = f.src.lastIndexOf("<", m.index);
      const tag = /^<([A-Z][\w$]*)/.exec(f.src.slice(tagStart, tagStart + 80));
      if (!tag) continue;
      const child = defaultImport(f, tag[1]);
      if (child && files.has(child)) out.push({ f: files.get(child), prop: m[1] ?? fnName });
    }
    return out;
  }

  function* callSites(f, callee, { member = "none" } = {}) {
    if (!f.mask.includes(callee)) return;
    const lead = member === "only" ? "(?<=\\.)" : member === "also" ? "(?<![\\w$])" : "(?<![\\w$.])";
    const re = new RegExp(`${lead}${callee.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\s*(?=[<(])`, "g");
    let m;
    while ((m = re.exec(f.mask))) {
      const before = f.mask.slice(Math.max(0, m.index - 40), m.index);
      if (/\bfunction\s*\*?\s*$/.test(before)) continue;
      let j = m.index + m[0].length;
      if (f.mask[j] === "<") {
        j = skipGeneric(f.mask, j);
        if (j < 0) continue;
        while (j < f.mask.length && isSpace(f.mask.charCodeAt(j))) j++;
      }
      if (f.mask[j] !== "(") continue;
      const { args, end } = splitArgs(f.mask, j);
      const after = f.mask.slice(end + 1, end + 40);
      if (
        /^\s*(:[^=;]*)?\{/.test(after) &&
        member !== "only" &&
        !/[=(,:?!&|]\s*$/.test(before) &&
        /(^|[\s;{}])$/.test(before) &&
        !/\breturn\s*$|\bawait\s*$/.test(before)
      ) {
        continue;
      }
      yield { index: m.index, args };
    }
  }

  function collectTargets(roots, argIndex, kind) {
    const found = [];
    const dynamics = [];
    const seenWrappers = new Set();
    const queue = [];
    let head = 0;
    for (const r of roots) queue.push({ ...r, argIndex, depth: 0 });
    while (head < queue.length) {
      const { f, callee, member, argIndex: ai, depth } = queue[head++];
      for (const site of callSites(f, callee, { member })) {
        const arg = site.args[ai];
        if (!arg) continue;
        const res = resolveExpr(f, arg[0], arg[1], depth);
        const line = lineOfIndexed(f, site.index);
        for (const n of res.names) found.push({ ...n, file: f.path, line });
        if (res.wrapper) {
          const { fn } = res.wrapper;
          const key = `${f.path}#${fn.name}#${fn.index}`;
          if (seenWrappers.has(key)) continue;
          seenWrappers.add(key);
          const next = { argIndex: fn.index, depth: depth + 1 };
          queue.push({ f, callee: fn.name, member: fn.method ? "also" : "none", ...next });
          for (const imp of importers(f, fn.name)) queue.push({ f: imp.f, callee: imp.local, member: "none", ...next });
          for (const p of propForwards(f, fn.name)) queue.push({ f: p.f, callee: p.prop, member: "none", ...next });
        } else if (res.dynamic) {
          dynamics.push({ file: f.path, line, expr: res.dynamic, kind });
        }
      }
    }
    return { found, dynamics, wrappers: [...seenWrappers] };
  }

  const usesModule = (f, re) => re.test(f.code);

  const invokeRoots = [];
  const listenRoots = [];
  const emitRoots = [];
  for (const f of files.values()) {
    if (f.src.includes("@tauri-apps/api/")) {
      if (usesModule(f, /["']@tauri-apps\/api\/core["']/)) invokeRoots.push({ f, callee: "invoke", member: "none" });
      const eventApi = usesModule(f, /["']@tauri-apps\/api\/(event|window|webview|webviewWindow)["']/);
      if (eventApi) {
        listenRoots.push({ f, callee: "listen", member: "none" }, { f, callee: "once", member: "none" });
        emitRoots.push({ f, callee: "emit", member: "none" }, { f, callee: "emitTo", member: "none" });
      }
    }
    if ((f.src.includes("listen") || f.src.includes("once")) && /\.\s*(?:listen|once)\b/.test(f.src)) {
      if (f.mask.includes("listen")) listenRoots.push({ f, callee: "listen", member: "only", literalOnly: true });
      if (f.mask.includes("once")) listenRoots.push({ f, callee: "once", member: "only", literalOnly: true });
    }
  }

  const invokes = collectTargets(invokeRoots, 0, "invoke");
  const listens = collectTargets(
    listenRoots.filter((r) => !r.literalOnly),
    0,
    "listen",
  );
  const memberListens = collectTargets(
    listenRoots.filter((r) => r.literalOnly),
    0,
    "listen",
  );
  listens.found.push(...memberListens.found);
  const frontEmits = collectTargets(emitRoots, 0, "emit");
  const frontEmitTo = collectTargets(
    emitRoots.filter((r) => r.callee === "emitTo"),
    1,
    "emit",
  );
  frontEmits.found.push(...frontEmitTo.found);

  const libLexed = lexRust(libSrc);
  const registered = new Set();
  {
    const at = libLexed.mask.indexOf("generate_handler!");
    if (at < 0) {
      return { fatal: "check-ipc: generate_handler! not found in src-tauri/src/handlers.rs", exitCode: 2 };
    }
    const open = libLexed.mask.indexOf("[", at);
    const close = matchBrace(libLexed.mask, open);
    const body = libLexed.code.slice(open + 1, close).replace(/#\[[^\]]*\]/g, "");
    for (const item of body.split(",")) {
      const p = item.trim();
      if (!p) continue;
      registered.add(p.split("::").pop());
    }
  }

  function ensureRustLexed(r) {
    if (r._lexed) return r;
    const lexed = lexRust(r.src);
    const tests = [];
    if (lexed.mask.includes("cfg(test)")) {
      const re = /#\[cfg\(test\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{/g;
      let m;
      while ((m = re.exec(lexed.mask))) {
        const open = m.index + m[0].length - 1;
        tests.push([m.index, matchBrace(lexed.mask, open)]);
      }
    }
    r._lexed = true;
    r.code = lexed.code;
    r.mask = lexed.mask;
    r.inTest = tests.length ? (i) => tests.some(([a, b]) => i >= a && i <= b) : () => false;
    return r;
  }

  const rust = rustFiles.map((abs, i) => ({
    abs,
    path: rel(abs),
    src: rustSources[i],
    _lexed: false,
    code: null,
    mask: null,
    lines: null,
    inTest: null,
  }));

  const rustConsts = new Map();
  const constDecls = [];
  const constPre = /\b(?:const|static)\s+(?:\/\*(?:[^*]|\*(?!\/))*\*\/\s*)*[A-Z_][A-Z0-9_]*\s*:\s*&(?:'static\s+)?str\s*=\s*"/;
  for (const r of rust) {
    if (!r.src.includes("str") || !constPre.test(r.src)) {
      continue;
    }
    ensureRustLexed(r);
    const re = /\b(?:const|static)\s+([A-Z_][A-Z0-9_]*)\s*:\s*&(?:'static\s+)?str\s*=\s*"([^"\\]*)"/g;
    let m;
    while ((m = re.exec(r.code))) {
      if (r.inTest(m.index)) continue;
      if (!rustConsts.has(m[1])) rustConsts.set(m[1], new Set());
      rustConsts.get(m[1]).add(m[2]);
      constDecls.push({ name: m[1], value: m[2], file: r.path, index: m.index });
    }
  }

  const rustEmits = [];
  function rustArgNames(r, a, b) {
    let text = r.code.slice(a, b).trim();
    text = text.replace(/^&\*?/, "").replace(/\.(to_string|to_owned|into|as_str|as_ref)\(\)$/, "").trim();
    const lit = /^"([^"\\]*)"$/.exec(text);
    if (lit) return [{ exact: lit[1] }];
    const fmt = /^format!\s*\(\s*"([^"]*)"/.exec(text);
    if (fmt) {
      const k = fmt[1].indexOf("{");
      return [k < 0 ? { exact: fmt[1] } : { prefix: fmt[1].slice(0, k) }];
    }
    const path = /^(?:[A-Za-z_][\w]*::)*([A-Z_][A-Z0-9_]*)$/.exec(text);
    if (path && rustConsts.has(path[1])) return [...rustConsts.get(path[1])].map((exact) => ({ exact }));
    return [];
  }
  for (const r of rust) {
    if (!/emit/i.test(r.src)) continue;
    ensureRustLexed(r);
    if (!/emit/i.test(r.mask)) continue;
    const re = /(?<![\w])([A-Za-z_]\w*emit\w*|emit\w*)\s*(?:::<[^>()]*>)?\s*\(/gi;
    let m;
    while ((m = re.exec(r.mask))) {
      if (r.inTest(m.index)) continue;
      if (/\bfn\s+$/.test(r.mask.slice(Math.max(0, m.index - 10), m.index))) continue;
      const open = r.mask.indexOf("(", m.index + m[1].length);
      const { args } = splitArgs(r.mask, open);
      for (const [a, b] of args.slice(0, 3)) {
        for (const n of rustArgNames(r, a, b)) rustEmits.push({ ...n, file: r.path, line: lineOfIndexed(r, m.index) });
      }
    }
  }

  {
    const byName = new Map();
    for (const d of constDecls) {
      let arr = byName.get(d.name);
      if (!arr) {
        arr = [];
        byName.set(d.name, arr);
      }
      arr.push(d);
    }
    if (byName.size) {
      const re = /(?<![\w])([A-Z_][A-Z0-9_]*)(?![\w])/g;
      for (const r of rust) {
        if (!r._lexed) {
          re.lastIndex = 0;
          let hit = false;
          let pm;
          while ((pm = re.exec(r.src))) {
            if (byName.has(pm[1])) {
              hit = true;
              break;
            }
          }
          if (!hit) continue;
          ensureRustLexed(r);
        }
        re.lastIndex = 0;
        let m;
        while ((m = re.exec(r.mask))) {
          const decls = byName.get(m[1]);
          if (!decls) continue;
          if (r.inTest(m.index)) continue;
          if (
            decls.some(
              (d) =>
                d.file === r.path &&
                d.index <= m.index &&
                m.index < d.index + 200 &&
                /^(?:pub(?:\([^)]*\))?\s+)?(?:const|static)\s+$/.test(
                  r.mask.slice(d.index, m.index).replace(/^.*?(?=(pub|const|static))/s, ""),
                ),
            )
          ) {
            continue;
          }
          const before = r.mask.slice(Math.max(0, m.index - 80), m.index);
          if (/\b(listen|once|listen_any|unlisten)\s*\([^;]*$/.test(before)) continue;
          for (const exact of rustConsts.get(m[1])) {
            rustEmits.push({ exact, file: r.path, line: lineOfIndexed(r, m.index), indirect: true });
          }
        }
      }
    }
  }

  const allowPath = join(rootDir, "scripts", "ipc-allowlist.json");
  const allow = existsSync(allowPath) ? JSON.parse(readFileSync(allowPath, "utf8")) : {};
  const allowErrors = [];
  for (const [section, entries] of Object.entries(allow)) {
    if (section.startsWith("$")) continue;
    for (const e of entries) {
      if (!e.reason || !String(e.reason).trim()) {
        allowErrors.push(`${section}: entry without a reason: ${JSON.stringify(e)}`);
      }
    }
  }
  const allowedCommands = new Set((allow.commands ?? []).map((e) => e.name));
  const allowedEvents = new Set((allow.events ?? []).map((e) => e.name));
  const allowedDynamic = (allow.dynamic ?? []).map((e) => ({ ...e, used: false }));
  const isAllowedDynamic = (d) => {
    const hit = allowedDynamic.find((e) => e.file === d.file && e.expr === d.expr && (!e.kind || e.kind === d.kind));
    if (hit) hit.used = true;
    return !!hit;
  };

  const BUILTIN_EVENT = /^tauri:\/\//;
  const errors = [];

  const invokedNames = new Set();
  for (const t of invokes.found) {
    if (t.prefix !== undefined) {
      let any = false;
      for (const c of registered) {
        if (c.startsWith(t.prefix)) {
          any = true;
          invokedNames.add(c);
        }
      }
      if (!any && !t.prefix.startsWith("plugin:")) {
        errors.push(`${t.file}:${t.line}: invoke of \`${t.prefix}...\` matches no registered command`);
      }
      continue;
    }
    invokedNames.add(t.exact);
    if (t.exact.startsWith("plugin:")) continue;
    if (!registered.has(t.exact) && !allowedCommands.has(t.exact)) {
      errors.push(`${t.file}:${t.line}: invoke("${t.exact}") is not registered in generate_handler! (src-tauri/src/handlers.rs)`);
    }
  }

  const emitted = [...rustEmits, ...frontEmits.found];
  const emittedExact = new Set();
  const emittedPrefixSet = new Set();
  for (const e of emitted) {
    if (e.exact !== undefined) emittedExact.add(e.exact);
    else if (e.prefix !== undefined) emittedPrefixSet.add(e.prefix);
  }
  const emittedPrefixes = [...emittedPrefixSet];
  const emitsMatch = (t) => {
    if (t.exact !== undefined) {
      if (emittedExact.has(t.exact)) return true;
      for (const p of emittedPrefixes) if (t.exact.startsWith(p)) return true;
      return false;
    }
    for (const ex of emittedExact) if (ex.startsWith(t.prefix)) return true;
    for (const p of emittedPrefixes) if (p.startsWith(t.prefix) || t.prefix.startsWith(p)) return true;
    return false;
  };
  for (const t of listens.found) {
    const name = t.exact ?? `${t.prefix}*`;
    if (t.exact !== undefined && BUILTIN_EVENT.test(t.exact)) continue;
    if (allowedEvents.has(name)) continue;
    if (!emitsMatch(t)) errors.push(`${t.file}:${t.line}: listen("${name}") has no emitter (Rust emit* call or frontend emit)`);
  }

  for (const d of [...invokes.dynamics, ...listens.dynamics]) {
    if (isAllowedDynamic(d)) continue;
    errors.push(`${d.file}:${d.line}: ${d.kind} target \`${d.expr}\` could not be resolved; resolve it statically or add it to scripts/ipc-allowlist.json ("dynamic") with a reason`);
  }
  for (const e of allowedDynamic) {
    if (!e.used) errors.push(`scripts/ipc-allowlist.json: stale "dynamic" entry ${e.file} \`${e.expr}\` (no such call site any more)`);
  }
  for (const name of allowedCommands) {
    if (registered.has(name)) errors.push(`scripts/ipc-allowlist.json: "commands" entry ${name} is registered now; remove it`);
  }
  errors.push(...allowErrors.map((e) => `scripts/ipc-allowlist.json: ${e}`));

  const neverInvoked = [...registered].filter((c) => !invokedNames.has(c)).sort();

  const emittedKeys = new Set(emittedExact);
  for (const p of emittedPrefixes) emittedKeys.add(`${p}*`);

  return {
    result: {
      ok: errors.length === 0,
      registered: registered.size,
      invokeSites: invokes.found.length,
      listenSites: listens.found.length,
      emittedNames: emittedKeys.size,
      wrappers: [...invokes.wrappers, ...listens.wrappers],
      errors,
      neverInvoked,
    },
    invokes,
    listens,
    exitCode: errors.length === 0 ? 0 : 1,
  };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const argv = process.argv.slice(2);
  const asJson = argv.includes("--json");
  const verbose = argv.includes("--verbose");
  runIpcCheck(ROOT).then((out) => {
    if (out.fatal) {
      console.error(out.fatal);
      process.exit(out.exitCode);
    }
    const { result, invokes, listens } = out;
    if (asJson) {
      console.log(JSON.stringify(result, null, 2));
    } else {
      console.log(
        `check-ipc: ${result.registered} registered commands, ${result.invokeSites} invoke targets, ${result.listenSites} listen targets, ${result.emittedNames} emitted event names, ${result.wrappers.length} wrappers followed`,
      );
      if (verbose) {
        for (const t of invokes.found) console.log(`  invoke  ${t.exact ?? `${t.prefix}*`}  (${t.file}:${t.line})`);
        for (const t of listens.found) console.log(`  listen  ${t.exact ?? `${t.prefix}*`}  (${t.file}:${t.line})`);
        for (const w of result.wrappers) console.log(`  wrapper ${w}`);
      }
      if (result.neverInvoked.length) {
        console.log(`\ninfo: ${result.neverInvoked.length} registered commands the frontend never invokes (CLI, MCP or dead code; not a failure):`);
        for (const c of result.neverInvoked) console.log(`  - ${c}`);
      }
      if (result.errors.length) {
        console.log(`\nFAIL: ${result.errors.length} IPC contract violation(s):`);
        for (const e of result.errors) console.log(`  - ${e}`);
      } else {
        console.log("\nOK: every invoke is registered and every listened event has an emitter.");
      }
    }
    process.exit(out.exitCode);
  });
}
