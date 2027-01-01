import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  appendFileSync, copyFileSync, existsSync, linkSync, mkdirSync, mkdtempSync, readFileSync,
  readdirSync, renameSync, rmSync, symlinkSync, writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { requiredReleaseFiles } from "./sign-updater.mjs";

const version = "1.0.4";
const names = requiredReleaseFiles(version);
const hash = (bytes) => createHash("sha256").update(bytes).digest("hex");
const targets = {
  "darwin-aarch64": "omniget_1.0.4_aarch64.app.tar.gz",
  "darwin-x86_64": "omniget_1.0.4_x64.app.tar.gz",
  "linux-x86_64": "omniget_1.0.4_amd64.AppImage",
  "windows-x86_64": "omniget_1.0.4_x64-setup.exe",
  "windows-x86_64-msi": "omniget_1.0.4_x64_en-US.msi",
};
const fullControl = "omniget-fullcontrol_1.0.4_x64.exe";

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), "omniget signing test "));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const input = join(root, "unsigned");
  const output = join(root, "signed");
  const calls = join(root, "calls");
  for (const dir of ["scripts/release", "docs/releases", "node_modules/@tauri-apps/cli", "unsigned"]) {
    mkdirSync(join(root, dir), { recursive: true });
  }
  const script = join(root, "scripts/release/sign-updater.mjs");
  copyFileSync(new URL("sign-updater.mjs", import.meta.url), script);
  copyFileSync(new URL("../make-latest-json.mjs", import.meta.url), join(root, "scripts/make-latest-json.mjs"));
  writeFileSync(join(root, "package.json"), JSON.stringify({ version }));
  writeFileSync(join(root, "docs/releases/v1.0.4.md"), "Fixture notes\n");
  writeFileSync(join(root, "dummy.key"), "unused");
  const stub = join(root, "node_modules/@tauri-apps/cli/tauri.js");
  writeFileSync(stub, [
    'const fs = require("node:fs"), path = require("node:path"), assert = require("node:assert/strict");',
    'const file = process.argv.at(-1);',
    'fs.appendFileSync("calls", path.basename(file)+"\\n");',
    'assert.deepEqual(process.argv.slice(2,-1), ["signer","sign","--app-version","1.0.4"]);',
    'assert.equal(fs.realpathSync(process.env.TAURI_SIGNING_PRIVATE_KEY_PATH), fs.realpathSync("dummy.key"));',
    'assert.equal(process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD, "fixture-password");',
    'assert.equal(process.env.TAURI_SIGNING_PRIVATE_KEY, undefined);',
    'fs.writeFileSync(file+".sig", "fixture-"+path.basename(file));',
  ].join("\n"));
  writeFileSync(join(root, "scripts/updater-signature.mjs"), [
    'import { basename } from "node:path";',
    'export function verifyUpdaterFile(file, sig) {',
    '  if (sig !== "fixture-" + basename(file)) throw Error("Invalid fixture signature");',
    '}',
  ].join("\n"));
  for (const name of names) writeFileSync(join(input, name), name);
  const sums = join(input, "SHA256SUMS");
  writeFileSync(sums, names.map((name) => hash(readFileSync(join(input, name))) + "  " + name + "\r\n").join(""));
  const run = () => spawnSync(process.execPath, [script, input, output], {
    cwd: root, encoding: "utf8", timeout: 12_000,
    env: {
      PATH: process.env.PATH, HOME: root, SystemRoot: process.env.SystemRoot,
      TAURI_SIGNING_PRIVATE_KEY_PATH: join(root, "dummy.key"),
      TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "fixture-password", TAURI_SIGNING_PRIVATE_KEY: "must-not-forward",
    },
  });
  return { input, output, calls, sums, stub, run };
}

test("stages all CI artifacts, signs five updates and the full control program and preserves the attested bytes", (t) => {
  const { input, output, sums, calls, run } = fixture(t);
  assert.equal(new Set(names).size, 23);
  const original = readFileSync(sums);
  const result = run();
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(readFileSync(calls, "utf8").trim().split("\n").sort(), [...Object.values(targets), fullControl].sort());
  assert.deepEqual(readdirSync(input).sort(), [...names, "SHA256SUMS"].sort());
  assert.equal(readdirSync(output).length, 31);
  assert.deepEqual(readFileSync(join(output, "SHA256SUMS")), original);
  assert.deepEqual(readFileSync(sums), original);
  for (const name of names) assert.deepEqual(readFileSync(join(input, name)), readFileSync(join(output, name)));
  assert.equal(readFileSync(join(output, fullControl + ".sig"), "utf8"), "fixture-" + fullControl);
  const latest = JSON.parse(readFileSync(join(output, "latest.json")));
  assert.equal(latest.version, version);
  assert.equal(latest.notes, "Fixture notes");
  assert.deepEqual(Object.keys(latest.platforms).sort(), Object.keys(targets).sort());
  for (const [platform, name] of Object.entries(targets)) {
    assert.equal(latest.platforms[platform].url, "https://getomniget.com/dl/v1.0.4/" + name);
    assert.equal(latest.platforms[platform].signature, "fixture-" + name);
  }
});

test("invalid packages and occupied output fail before the signer runs", (t) => {
  for (const problem of ["extra", "latest", "signature", "missing", "duplicate", "bad sum", "wrong version", "path", "link", "hardlink", "occupied", "no full control"]) {
    const { input, output, sums, calls, run } = fixture(t);
    const file = join(input, targets["windows-x86_64-msi"]);
    const lines = readFileSync(sums, "utf8").split("\r\n");
    if (problem === "extra") {
      writeFileSync(join(input, "other"), "extra");
      appendFileSync(sums, hash("extra") + "  other\n");
    }
    if (problem === "latest") writeFileSync(join(input, "latest.json"), "{}");
    if (problem === "signature") writeFileSync(file + ".sig", "old");
    if (problem === "missing") writeFileSync(sums, lines.slice(1).join("\n"));
    if (problem === "no full control") rmSync(join(input, fullControl));
    if (problem === "duplicate") appendFileSync(sums, lines[0] + "\n");
    if (problem === "path") writeFileSync(sums, lines.join("\n").replace("  ", "  ./"));
    if (problem === "bad sum") appendFileSync(file, "changed");
    if (problem === "wrong version") renameSync(file, file.replace("1.0.4", "1.0.3"));
    if (problem === "link" || problem === "hardlink") {
      const other = join(input, "..", "same-bytes");
      renameSync(file, other);
      // WHY: file symlinks need a privilege on Windows; a junction is a link anyone can create.
      if (problem === "link" && process.platform === "win32") symlinkSync(join(input, ".."), file, "junction");
      else if (problem === "link") symlinkSync(other, file);
      else linkSync(other, file);
    }
    if (problem === "occupied") {
      mkdirSync(output);
      writeFileSync(join(output, "keep"), "existing");
    }
    const result = run();
    assert.equal(result.status, 1, problem + ": " + result.stderr);
    assert.equal(existsSync(calls), false, problem);
    if (problem === "occupied") assert.equal(readFileSync(join(output, "keep"), "utf8"), "existing");
    else assert.equal(existsSync(output), false);
  }
});

test("signer failures and bad signatures expose neither credentials nor partial output", (t) => {
  for (const code of [
    'console.error(process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD); process.exit(1);',
    'fs.writeFileSync(file+".sig", "invalid");',
    'fs.appendFileSync(file, "changed");',
    'fs.appendFileSync(path.join(path.dirname(file),"SHA256SUMS"), "changed");',
  ]) {
    const { stub, run, output, calls } = fixture(t);
    mkdirSync(output);
    appendFileSync(stub, "\n" + code);
    const result = run();
    assert.equal(result.status, 1);
    assert.equal(existsSync(calls), true);
    assert.doesNotMatch(result.stderr + result.stdout, /fixture-password|must-not-forward/);
    assert.deepEqual(readdirSync(output), []);
  }
});
