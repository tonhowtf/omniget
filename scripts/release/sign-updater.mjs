#!/usr/bin/env node
// Verify the CI attestation for SHA256SUMS separately before invoking this local step.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  constants, copyFileSync, createReadStream, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync,
  readdirSync, realpathSync, renameSync, rmSync, writeFileSync,
} from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { verifyUpdaterFile } from "../updater-signature.mjs";

const root = fileURLToPath(new URL("../../", import.meta.url));
const base = "https://getomniget.com/dl";
export const updates = {
  "darwin-aarch64": "aarch64.app.tar.gz",
  "darwin-x86_64": "x64.app.tar.gz",
  "linux-x86_64": "amd64.AppImage",
  "windows-x86_64": "x64-setup.exe",
  "windows-x86_64-msi": "x64_en-US.msi",
};

const fullControl = (version) => "omniget-fullcontrol_" + version + "_x64.exe";

function check(ok, message) {
  if (!ok) throw new Error(message);
}

export function requiredReleaseFiles(version) {
  check(typeof version === "string" && /^\d+\.\d+\.\d+$/.test(version), "Expected a stable release version");
  const cli = "omniget-cli-" + version + "-";
  return [
    "omniget-" + version + "-1.x86_64.rpm",
    "omniget-chrome-extension-v" + version + ".zip",
    cli + "aarch64-apple-darwin.tar.gz",
    cli + "aarch64-pc-windows-msvc.zip",
    cli + "x86_64-apple-darwin.tar.gz",
    cli + "x86_64-pc-windows-msvc.zip",
    cli + "x86_64-unknown-linux-gnu.tar.gz",
    ...[...Object.values(updates), "aarch64.dmg", "x64.dmg", "amd64.deb", "x64-portable.zip", "amd64.AppImage.zsync",
      "arm64-setup.exe", "arm64_en-US.msi", "arm64-portable.zip"]
      .map((suffix) => "omniget_" + version + "_" + suffix),
    "omniget-mcp.mcpb",
    fullControl(version),
    "server.json",
  ].sort();
}

function regular(file) {
  const stat = lstatSync(file);
  check(stat.isFile() && stat.nlink === 1 && stat.size > 0, "Expected a nonempty regular file without links");
  return stat.size;
}

async function digest(file) {
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return hash.digest("hex");
}

function readChecksums(input, files) {
  check(lstatSync(input).isDirectory(), "Expected a CI artifact directory");
  const required = new Set([...files, "SHA256SUMS"]);
  const entries = readdirSync(input);
  check(entries.length === required.size && entries.every((f) => required.has(f)), "Unexpected or missing CI artifacts");
  const path = join(input, "SHA256SUMS");
  check(regular(path) <= 64 * 1024, "Oversized SHA256SUMS");
  const bytes = readFileSync(path);
  const sums = new Map();
  for (const line of bytes.toString("utf8").replace(/\r?\n$/, "").split(/\r?\n/)) {
    const match = /^([a-f0-9]{64}) [ *]([A-Za-z0-9_.-]+)$/.exec(line);
    check(match && files.includes(match[2]) && !sums.has(match[2]), "Invalid or duplicate checksum");
    sums.set(match[2], match[1]);
  }
  check(sums.size === files.length, "Missing checksum");
  return { bytes, sums };
}

function signingEnv(env) {
  const key = process.env.TAURI_SIGNING_PRIVATE_KEY_PATH || join(homedir(), ".tauri", "omniget-updater.key");
  check(lstatSync(key, { throwIfNoEntry: false })?.isFile(), "Local updater key not found");
  let password = process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD;
  if (password === undefined) {
    check(process.platform === "darwin", "Set the local updater password");
    const result = spawnSync("/usr/bin/security", ["find-generic-password", "-s", "omniget-updater", "-w"], {
      env, stdio: ["ignore", "pipe", "ignore"], encoding: "utf8", timeout: 90_000,
    });
    check(result.status === 0, "Updater password unavailable");
    password = result.stdout.replace(/\r?\n$/, "");
  }
  return { ...env, TAURI_SIGNING_PRIVATE_KEY_PATH: resolve(key), TAURI_SIGNING_PRIVATE_KEY_PASSWORD: password };
}

function run(args, env, message) {
  const result = spawnSync(process.execPath, args, { cwd: root, env, stdio: "ignore", timeout: 120_000 });
  check(result.status === 0, message);
}

async function signRelease(input, output) {
  const { version } = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
  const files = requiredReleaseFiles(version);
  const { bytes, sums } = readChecksums(input, files);
  const notes = join(root, "docs/releases/v" + version + ".md");
  const text = readFileSync(notes, "utf8").trim();
  check(text, "Missing release notes");
  check(output !== input && !output.startsWith(input + sep), "Output must be outside the CI directory");
  const dest = lstatSync(output, { throwIfNoEntry: false });
  check(!dest || (dest.isDirectory() && !readdirSync(output).length), "Output directory must be empty");
  mkdirSync(dirname(output), { recursive: true });
  const stage = mkdtempSync(join(dirname(output), ".sign-updater-"));
  try {
    writeFileSync(join(stage, "SHA256SUMS"), bytes, { flag: "wx" });
    for (const name of files) {
      const source = join(input, name);
      const copy = join(stage, name);
      regular(source);
      copyFileSync(source, copy, constants.COPYFILE_EXCL | constants.COPYFILE_FICLONE);
      check(await digest(copy) === sums.get(name), "Checksum mismatch for " + name);
    }

    const env = { HOME: homedir(), PATH: process.env.PATH, SystemRoot: process.env.SystemRoot };
    const local = signingEnv(env);
    const cli = join(root, "node_modules/@tauri-apps/cli/tauri.js");
    const signatures = new Map();
    const sign = (name) => {
      const file = join(stage, name);
      run([cli, "signer", "sign", "--app-version", version, file], local, "Signing failed for " + name);
      check(regular(file + ".sig") <= 16 * 1024, "Oversized updater signature");
      const signature = readFileSync(file + ".sig", "utf8").trim();
      verifyUpdaterFile(file, signature);
      return signature;
    };
    for (const [platform, suffix] of Object.entries(updates)) {
      const name = "omniget_" + version + "_" + suffix;
      signatures.set(platform, { signature: sign(name), url: base + "/v" + version + "/" + name });
    }
    sign(fullControl(version));

    run([join(root, "scripts/make-latest-json.mjs"), stage, "--notes", notes, "--base", base], env, "Manifest creation failed");
    const latest = JSON.parse(readFileSync(join(stage, "latest.json"), "utf8"));
    check(latest.version === version && latest.notes === text && Object.keys(latest.platforms).length === signatures.size,
      "Unexpected updater manifest");
    for (const [platform, expected] of signatures) {
      const actual = latest.platforms[platform];
      check(actual?.url === expected.url && actual.signature === expected.signature, "Invalid updater entry for " + platform);
    }
    check(readdirSync(stage).length === files.length + signatures.size + 3
      && readFileSync(join(stage, "SHA256SUMS")).equals(bytes), "Release inventory changed while signing");
    for (const name of files) {
      const file = join(stage, name);
      regular(file);
      check(await digest(file) === sums.get(name), "Artifact changed while signing " + name);
    }
    renameSync(stage, output);
  } catch (error) {
    rmSync(stage, { recursive: true, force: true });
    throw error;
  }
}

if (process.argv[1] && existsSync(process.argv[1]) && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    check(process.argv.length === 4, "Usage: node scripts/release/sign-updater.mjs <ci-dir> <empty-output-dir>");
    await signRelease(resolve(process.argv[2]), resolve(process.argv[3]));
    console.log("Verified six signatures and prepared the release directory.");
  } catch (error) {
    console.error("sign-updater: " + error.message);
    process.exitCode = 1;
  }
}
