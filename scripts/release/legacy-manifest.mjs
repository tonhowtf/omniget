#!/usr/bin/env node
// OmniGet 0.10.1 and older read latest.json from the GitHub release and only trust the first updater key.
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { verifyUpdaterSignature } from "../updater-signature.mjs";
import { updates } from "./sign-updater.mjs";

const root = fileURLToPath(new URL("../../", import.meta.url));
const FIRST_PUBKEY =
  "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDYyOTlEMzE0MUJDMkREMTkKUldRWjNjSWJGTk9aWWtnazV5aTdTNTZ4dk93TVh3cUpxSWlpclRXNjlwYXA1ZXdrdlZsYUxQYzkK";

export function signWithTauri(file) {
  const cli = join(root, "node_modules/@tauri-apps/cli/tauri.js");
  const result = spawnSync(process.execPath, [cli, "signer", "sign", file], {
    cwd: root, stdio: "ignore", timeout: 300_000,
  });
  if (result.status !== 0) throw new Error("signing with the first updater key failed");
  return readFileSync(file + ".sig", "utf8").trim();
}

export function legacyManifest({ dir, version, notes, sign = signWithTauri, pubkey = FIRST_PUBKEY }) {
  const stage = mkdtempSync(join(tmpdir(), "omniget-first-key-"));
  try {
    const platforms = {};
    for (const [platform, suffix] of Object.entries(updates)) {
      const name = `omniget_${version}_${suffix}`;
      const copy = join(stage, name);
      copyFileSync(join(dir, name), copy);
      const signature = sign(copy);
      verifyUpdaterSignature(pubkey, signature, () => readFileSync(copy));
      rmSync(copy);
      platforms[platform] = {
        signature,
        url: `https://github.com/tonhowtf/omniget/releases/download/v${version}/${name}`,
      };
    }
    return { version, notes, pub_date: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"), platforms };
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

if (process.argv[1] && existsSync(process.argv[1]) && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const [dir, notes, output] = process.argv.slice(2);
    if (!output) throw new Error("usage: legacy-manifest.mjs <release-dir> <notes-file> <latest.json>");
    if (!process.env.TAURI_SIGNING_PRIVATE_KEY) {
      throw new Error("TAURI_SIGNING_PRIVATE_KEY is empty: without the first updater key, OmniGet 0.10.1 cannot update");
    }
    const { version } = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
    const manifest = legacyManifest({ dir: resolve(dir), version, notes: readFileSync(notes, "utf8").trim() });
    writeFileSync(output, JSON.stringify(manifest, null, 2) + "\n", { flag: "wx" });
    console.log(`latest.json for the GitHub release: ${version}, ${Object.keys(manifest.platforms).join(", ")}`);
  } catch (error) {
    console.error("legacy-manifest: " + error.message);
    process.exitCode = 1;
  }
}
