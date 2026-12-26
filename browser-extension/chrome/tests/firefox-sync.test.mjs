import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const chrome = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const syncSource = fs.readFileSync(path.join(chrome, "..", "sync.mjs"), "utf8");
const shared = new Set([...syncSource.matchAll(/"((?:src|popup|pages)\/[^"]+)"/g)].map((m) => m[1]));

function localRefs(rel) {
  const text = fs.readFileSync(path.join(chrome, rel), "utf8");
  const pattern = rel.endsWith(".html")
    ? /(?:src|href)="([^"#?:]+\.(?:js|css|html))"/g
    : /(?:from|import)\s+["'](\.{1,2}\/[^"']+)["']/g;
  return [...text.matchAll(pattern)].map((m) => path.posix.normalize(path.posix.join(path.posix.dirname(rel), m[1])));
}

test("every file the Firefox copy needs is on the sync list", () => {
  const manifest = JSON.parse(fs.readFileSync(path.join(chrome, "../firefox/manifest.json"), "utf8"));
  const entries = [
    ...manifest.background.scripts,
    manifest.action.default_popup,
    manifest.sidebar_action.default_panel,
    manifest.options_ui.page,
  ];
  const todo = [...shared].filter((rel) => /\.(js|html)$/.test(rel));
  const seen = new Set();
  const dirs = syncSource.match(/const SHARED_DIRS\s*=\s*\[([^\]]*)\]/)?.[1] ?? "";
  const sharedDirs = new Set([...dirs.matchAll(/"([^"]+)"/g)].map((m) => m[1]));
  const missing = new Set();
  for (const rel of [...entries, ...Object.values(manifest.icons), ...Object.values(manifest.action.default_icon)]) {
    const copied = shared.has(rel) || sharedDirs.has(rel.split("/")[0]);
    if (!copied || !fs.existsSync(path.join(chrome, rel))) missing.add(rel);
  }
  while (todo.length > 0) {
    const rel = todo.pop();
    if (seen.has(rel)) continue;
    seen.add(rel);
    for (const ref of localRefs(rel)) {
      if (!fs.existsSync(path.join(chrome, ref))) continue;
      if (!shared.has(ref)) missing.add(ref);
      if (/\.(js|html)$/.test(ref)) todo.push(ref);
    }
  }
  assert.deepEqual([...missing].sort(), []);
});
