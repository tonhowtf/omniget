import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const dist = path.join(root, "node_modules", "pdfjs-dist");
const out = path.join(root, "static", "vendor", "pdfjs");
const STAMP_REV = "2";
const SKIP_WASM = new Set([
  "quickjs-eval.wasm",
  "quickjs-eval.js",
  "LICENSE_QUICKJS",
  "LICENSE_PDFJS_QUICKJS",
  "openjpeg_nowasm_fallback.js",
  "jbig2_nowasm_fallback.js",
]);

export function setupPdfjs() {
  if (!existsSync(dist)) return false;
  const version = JSON.parse(readFileSync(path.join(dist, "package.json"), "utf8")).version;
  const stampValue = `${version}-${STAMP_REV}`;
  const stamp = path.join(out, ".version");
  if (existsSync(stamp) && readFileSync(stamp, "utf8") === stampValue) return true;
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  cpSync(path.join(dist, "legacy", "build", "pdf.worker.min.mjs"), path.join(out, "pdf.worker.min.mjs"));
  const wasmSrc = path.join(dist, "wasm");
  if (existsSync(wasmSrc)) {
    cpSync(wasmSrc, path.join(out, "wasm"), {
      recursive: true,
      filter: (src) => !SKIP_WASM.has(path.basename(src)),
    });
  }
  for (const dir of ["cmaps", "standard_fonts"]) {
    if (existsSync(path.join(dist, dir))) cpSync(path.join(dist, dir), path.join(out, dir), { recursive: true });
  }
  cpSync(path.join(dist, "web", "pdf_viewer.css"), path.join(out, "pdf_viewer.css"));
  writeFileSync(stamp, stampValue);
  return true;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  console.log(setupPdfjs() ? "pdf.js runtime ready in static/vendor/pdfjs" : "pdfjs-dist not installed");
}
