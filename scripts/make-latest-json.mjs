#!/usr/bin/env node
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { verifyUpdaterFile } from "./updater-signature.mjs";

const args = process.argv.slice(2);
const dir = args.find((a) => !a.startsWith("--"));
if (!dir) {
  console.error("usage: make-latest-json.mjs <dir> [--base URL] [--notes FILE]");
  process.exit(1);
}
const flag = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const base = (flag("--base") ?? "https://getomniget.com/dl").replace(/\/+$/, "");
const notesFile = flag("--notes");

const root = resolve(fileURLToPath(new URL("..", import.meta.url)));
const version = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).version;

const PLATFORMS = [
  ["aarch64.app.tar.gz.sig", "darwin-aarch64"],
  ["x64.app.tar.gz.sig", "darwin-x86_64"],
  ["universal.app.tar.gz.sig", "darwin-universal"],
  ["amd64.AppImage.sig", "linux-x86_64"],
  ["aarch64.AppImage.sig", "linux-aarch64"],
  ["x64-setup.exe.sig", "windows-x86_64"],
  ["x64_en-US.msi.sig", "windows-x86_64-msi"],
];

const manifest = {
  version,
  notes: notesFile ? readFileSync(notesFile, "utf8").trim() : "",
  pub_date: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
  platforms: {},
};

const files = readdirSync(dir);
for (const [suffix, platform] of PLATFORMS) {
  const sig = files.find((f) => f.endsWith(`_${version}_${suffix}`));
  if (!sig && platform === "windows-x86_64-msi" && files.some((f) => f.endsWith(`_${version}_x64_en-US.msi`))) {
    throw new Error("missing updater signature for the Windows MSI");
  }
  if (!sig) continue;
  const bundle = sig.slice(0, -".sig".length);
  if (!files.includes(bundle)) {
    console.error(`missing ${bundle} next to ${sig}`);
    process.exit(1);
  }
  const signature = readFileSync(join(dir, sig), "utf8").trim();
  verifyUpdaterFile(join(dir, bundle), signature);
  const deltas = [];
  for (const df of files) {
    if (!df.startsWith(`${bundle}.from-`) || !df.endsWith(".omnidelta.json")) continue;
    const meta = JSON.parse(readFileSync(join(dir, df), "utf8"));
    const sigFile = `${meta.patch_file}.sig`;
    deltas.push({
      from_version: meta.from_version,
      from_sha256: meta.from_sha256,
      to_sha256: meta.to_sha256,
      patch_sha256: meta.patch_sha256,
      patch_size: meta.patch_size,
      algorithm: meta.algorithm,
      url: `${base}/v${version}/${meta.patch_file}`,
      ...(files.includes(sigFile)
        ? { signature: readFileSync(join(dir, sigFile), "utf8").trim() }
        : {}),
    });
  }
  manifest.platforms[platform] = {
    signature,
    url: `${base}/v${version}/${bundle}`,
    ...(deltas.length > 0 ? { deltas } : {}),
  };
}

const universal = manifest.platforms["darwin-universal"];
if (universal) {
  manifest.platforms["darwin-aarch64"] ??= universal;
  manifest.platforms["darwin-x86_64"] ??= universal;
  delete manifest.platforms["darwin-universal"];
}

if (Object.keys(manifest.platforms).length === 0) {
  console.error(`no updater bundles for ${version} in ${dir}`);
  process.exit(1);
}
writeFileSync(join(dir, "latest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log(`latest.json: ${version}, ${Object.keys(manifest.platforms).join(", ")}`);
