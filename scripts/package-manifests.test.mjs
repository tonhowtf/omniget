import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./package-manifests.mjs", import.meta.url));
const zipSha = "ab".repeat(32);
const armSha = "cd".repeat(32);
const intelSha = "ef".repeat(32);
const sums = (v) =>
  [
    `${zipSha}  omniget_${v}_x64-portable.zip`,
    `${armSha} *omniget_${v}_aarch64.dmg`,
    `${intelSha}  omniget_${v}_x64.dmg`,
    "",
  ].join("\n");

function release(t, version, checksums = sums(version)) {
  const dir = mkdtempSync(join(tmpdir(), "omniget-packages-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, "latest.json"), JSON.stringify({ version }));
  writeFileSync(join(dir, "SHA256SUMS"), checksums);
  return {
    run: () => spawnSync(process.execPath, [script, dir], { encoding: "utf8" }),
    read: (name) => readFileSync(join(dir, "packages", name), "utf8"),
    generated: () => existsSync(join(dir, "packages")),
  };
}

test("scoop manifest installs the portable zip and keeps data across updates", (t) => {
  const { run, read } = release(t, "1.0.4");
  const result = run();
  assert.equal(result.status, 0, result.stderr);
  const scoop = JSON.parse(read("scoop/omniget.json"));
  assert.equal(scoop.version, "1.0.4");
  assert.equal(scoop.license, "GPL-3.0-only");
  assert.equal(
    scoop.architecture["64bit"].url,
    "https://github.com/tonhowtf/omniget/releases/download/v1.0.4/omniget_1.0.4_x64-portable.zip",
  );
  assert.equal(scoop.architecture["64bit"].hash, zipSha);
  assert.deepEqual(scoop.shortcuts, [["omniget.exe", "OmniGet"]]);
  assert.equal(scoop.persist, "data");
  assert.match(scoop.pre_install.join("\n"), /portable\.txt/);
  assert.equal(scoop.checkver.github, "https://github.com/tonhowtf/omniget");
  assert.match(scoop.autoupdate.architecture["64bit"].url, /v\$version\/omniget_\$version_x64-portable\.zip$/);
  assert.match(scoop.autoupdate.hash.url, /\/SHA256SUMS$/);
});

test("homebrew cask pins both dmgs by architecture", (t) => {
  const { run, read } = release(t, "1.0.4");
  assert.equal(run().status, 0);
  const cask = read("homebrew/omniget.rb");
  assert.match(cask, /^cask "omniget" do$/m);
  assert.match(cask, /arch arm: "aarch64", intel: "x64"/);
  assert.match(cask, /version "1\.0\.4"/);
  assert.ok(cask.includes(`sha256 arm:   "${armSha}",\n         intel: "${intelSha}"`));
  assert.ok(cask.includes('url "https://github.com/tonhowtf/omniget/releases/download/v#{version}/omniget_#{version}_#{arch}.dmg"'));
  assert.match(cask, /depends_on :macos/);
  assert.match(cask, /app "omniget\.app"/);
  assert.match(cask, /zap trash:/);
  const desc = cask.match(/desc "(.+)"/)[1];
  assert.ok(desc.length <= 80);
  assert.doesNotMatch(desc, /^(A|An|The) |macOS|Mac\b/);
});

test("a missing, duplicated or malformed checksum fails before writing", (t) => {
  for (const checksums of [
    sums("1.0.4").replace(/.*portable\.zip\n/, ""),
    sums("1.0.4") + `${armSha}  omniget_1.0.4_aarch64.dmg\n`,
    sums("1.0.4").replace(intelSha, "bad"),
  ]) {
    const { run, generated } = release(t, "1.0.4", checksums);
    const result = run();
    assert.equal(result.status, 1);
    assert.match(result.stderr, /SHA256SUMS|sha256/);
    assert.equal(generated(), false);
  }
});

test("a non-stable version fails before writing", (t) => {
  for (const version of [null, "1.2", "1.0.4-beta.1", "../1.0.4"]) {
    const { run, generated } = release(t, version);
    const result = run();
    assert.equal(result.status, 1);
    assert.match(result.stderr, /version/);
    assert.equal(generated(), false);
  }
});
