import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { packageMcpb } from "./package-mcpb.mjs";

const root = fileURLToPath(new URL("..", import.meta.url));
const manifest = "src-tauri/omniget-cli/mcpb/manifest.json";
const version = JSON.parse(readFileSync(join(root, "package.json"))).version;
const arm = "omniget-cli-" + version + "-aarch64-apple-darwin.tar.gz";
const sha256 = (data) => createHash("sha256").update(data).digest("hex");

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), "omniget-mcpb-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const file of ["package.json", "server.json", manifest, "src-tauri/icons/icon.png"]) {
    mkdirSync(dirname(join(dir, file)), { recursive: true });
    copyFileSync(join(root, file), join(dir, file));
  }
  const out = join(dir, "output");
  return { dir, out, run: () => packageMcpb(dir, out, dir) };
}

test("version, platform commands and registry URL must match the release", async (t) => {
  const { dir, run } = fixture(t);
  for (const [file, edit, error] of [
    [manifest, (m) => m.version = "0.0.0-test", /version mismatch/],
    [manifest, (m) => m.server.mcp_config.platform_overrides.win32.command = "other.exe", /layout/],
    ["server.json", (s) => s.packages[0].identifier = "other.mcpb", /registry entry/],
  ]) {
    const path = join(dir, file);
    const original = readFileSync(path);
    const value = JSON.parse(original);
    edit(value);
    writeFileSync(path, JSON.stringify(value));
    await assert.rejects(run(), error);
    writeFileSync(path, original);
  }
});

test("an existing output directory must be empty", async (t) => {
  const { dir } = fixture(t);
  const original = readFileSync(join(dir, "server.json"));
  await assert.rejects(packageMcpb(dir, dir, dir), /must be empty/);
  assert.deepEqual(readFileSync(join(dir, "server.json")), original);
});

test("bad or ambiguous checksums leave no partial package", async (t) => {
  const { dir, out, run } = fixture(t);
  writeFileSync(join(dir, arm), "fixture");
  const line = sha256("fixture") + "  " + arm + "\n";
  for (const sums of ["", line + line, sha256("other") + "  " + arm]) {
    writeFileSync(join(dir, "SHA256SUMS"), sums);
    await assert.rejects(run(), /checksum/i);
    assert.deepEqual(readdirSync(out), []);
  }
});

test("a CLI archive must contain the adapter", { skip: process.platform !== "darwin" }, async (t) => {
  const { dir, out, run } = fixture(t);
  execFileSync("/usr/bin/tar", ["-czf", arm, "package.json"], { cwd: dir });
  writeFileSync(join(dir, "SHA256SUMS"), sha256(readFileSync(join(dir, arm))) + "  " + arm);
  await assert.rejects(run(), /single omniget-mcp/);
  assert.deepEqual(readdirSync(out), []);
});

const cli = process.env.MCPB_TEST_CLI_DIR;
const needsArtifacts = process.platform !== "darwin" || !cli;
test("a mismatched macOS architecture fails before packaging", { skip: needsArtifacts }, async (t) => {
  const { dir, out, run } = fixture(t);
  copyFileSync(join(cli, arm.replace("aarch64", "x86_64")), join(dir, arm));
  writeFileSync(join(dir, "SHA256SUMS"), sha256(readFileSync(join(dir, arm))) + "  " + arm);
  await assert.rejects(run(), /Expected macOS arm64/);
  assert.deepEqual(readdirSync(out), []);
});

test("real CLI bundles yield repeatable bytes and a matching registry hash", { skip: needsArtifacts }, async (t) => {
  const { dir, out } = fixture(t);
  const template = readFileSync(join(dir, "server.json"));
  const first = await packageMcpb(cli, out, dir);
  assert.equal(await packageMcpb(cli, join(dir, "again"), dir), first);
  const packed = join(out, "omniget-mcp.mcpb");
  assert.equal(sha256(readFileSync(packed)), first);
  assert.deepEqual(readdirSync(out).sort(), ["omniget-mcp.mcpb", "server.json"]);
  assert.deepEqual(readFileSync(join(dir, "server.json")), template);
  const expected = JSON.parse(template);
  expected.packages[0].fileSha256 = first;
  assert.deepEqual(JSON.parse(readFileSync(join(out, "server.json"))), expected);
  assert.deepEqual(execFileSync("/usr/bin/tar", ["-xOf", packed, "manifest.json"]), readFileSync(join(dir, manifest)));
});
