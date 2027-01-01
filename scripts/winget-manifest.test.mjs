import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./winget-manifest.mjs", import.meta.url));
const sha = "ab".repeat(32);
const current = "1.0.4";
const historical = "0.10.1";
const checksum = (version) => `${sha}  omniget_${version}_x64-setup.exe\n`;

function release(t, version, sums = checksum(version), notes = "") {
  const dir = mkdtempSync(join(tmpdir(), "omniget-winget-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const latest = { version, notes, pub_date: "2025-10-01T23:55:00Z" };
  writeFileSync(join(dir, "latest.json"), JSON.stringify(latest));
  writeFileSync(join(dir, "SHA256SUMS"), sums);
  const output = join(dir, "winget", "manifests", "t", "tonhowtf", "OmniGet");
  return {
    run: (...args) => spawnSync(process.execPath, [script, dir, ...args], { encoding: "utf8" }),
    read: (suffix) => readFileSync(join(output, version, `tonhowtf.OmniGet${suffix}.yaml`), "utf8"),
    generated: () => existsSync(join(dir, "winget")),
  };
}

test("an older release supplies its own version, installer digest and links", (t) => {
  const sums = checksum(historical).replace("  ", " *");
  const { run, read } = release(t, historical, sums, "## Changes\nThe release notes");
  const result = run("--date", "2024-02-29");
  assert.equal(result.status, 0, result.stderr);
  for (const suffix of ["", ".installer", ".locale.en-US"]) {
    assert.ok(read(suffix).includes(`PackageVersion: ${historical}\n`));
  }
  const installer = read(".installer");
  const releases = "https://github.com/tonhowtf/omniget/releases";
  const setup = `omniget_${historical}_x64-setup.exe`;
  assert.ok(installer.includes(`InstallerUrl: ${releases}/download/v${historical}/${setup}\n`));
  assert.ok(installer.includes(`InstallerSha256: ${sha.toUpperCase()}\n`));
  const entries = installer.match(/^AppsAndFeaturesEntries:\n((?:[- ] .*\n)+)/m);
  assert.ok(entries?.[1].split("\n").includes(`  DisplayVersion: ${historical}`), "DisplayVersion belongs to AppsAndFeaturesEntries");
  assert.match(installer, /^ReleaseDate: 2024-02-29$/m);
  const locale = read(".locale.en-US");
  assert.ok(locale.includes("ReleaseNotes: |-\n  Changes\n  The release notes\n"));
  assert.ok(locale.includes(`ReleaseNotesUrl: ${releases}/tag/v${historical}\n`));
});

test("release notes over 10000 characters are truncated on a line boundary", (t) => {
  const longNotes = Array.from({ length: 220 }, (_, i) => `- Entry ${String(i + 1).padStart(3, "0")}: ${"x".repeat(48)}`).join("\n");
  assert.ok(longNotes.length > 10000);
  const { run, read } = release(t, current, checksum(current), longNotes);
  const result = run();
  assert.equal(result.status, 0, result.stderr);
  const locale = read(".locale.en-US");
  const match = locale.match(/ReleaseNotes: \|-\n([\s\S]*?)\nReleaseNotesUrl:/);
  assert.ok(match, "expected ReleaseNotes block");
  const extracted = match[1].replace(/^  /gm, "");
  assert.ok(extracted.length <= 10000, `expected <= 10000 chars, got ${extracted.length}`);
  assert.ok(extracted.endsWith("\n..."), "expected clean ellipsis terminator");
  const lastContentLine = extracted.split("\n").slice(-2, -1)[0];
  assert.match(lastContentLine, /^- Entry \d{3}: x{48}$/, "expected truncation on a full line");
});

test("one oversized line keeps its text and never splits an emoji", (t) => {
  const notes = (locale) => locale.match(/ReleaseNotes: \|-\n([\s\S]*?)\nReleaseNotesUrl:/)[1].replace(/^  /gm, "");
  const cases = [`## Changes\n${"word ".repeat(3000)}`, `Changes\n${"x".repeat(12000)}`, `a${"\u{1F600}".repeat(6000)}`, `${"\u{1F600}".repeat(6000)}`];
  for (const long of cases) {
    const { run, read } = release(t, current, checksum(current), long);
    const result = run();
    assert.equal(result.status, 0, result.stderr);
    const text = notes(read(".locale.en-US"));
    assert.ok(text.length <= 10000 && text.length > 9900, `got ${text.length}`);
    assert.ok(text.endsWith("\n..."));
    assert.ok(!text.includes("\uFFFD"), "an emoji was split");
  }
});

test("an unknown publication date and empty notes are omitted", (t) => {
  const { run, read } = release(t, current);
  const result = run();
  assert.equal(result.status, 0, result.stderr);
  assert.doesNotMatch(read(".installer"), /^ReleaseDate:/m);
  assert.doesNotMatch(read(".locale.en-US"), /^ReleaseNotes:/m);
});

test("an invalid or missing explicit date never writes manifests", (t) => {
  const { run, generated } = release(t, current);
  for (const args of [[], ["2025-02-29"], ["2026-2-01"], ["tomorrow"]]) {
    const result = run("--date", ...args);
    assert.equal(result.status, 1);
    assert.match(result.stderr, /YYYY-MM-DD/);
    assert.equal(generated(), false);
  }
});

test("malformed versions and mismatched, duplicate or invalid checksums fail before writing", (t) => {
  for (const [version, sums, error] of [
    [null, checksum(current), /version/],
    ["../1.2.3", checksum(current), /version/],
    ["1.2", checksum(current), /version/],
    [historical, checksum(current), /SHA256SUMS/],
    [current, checksum(current).repeat(2), /SHA256SUMS/],
    [current, checksum(current).replace(sha, "bad"), /invalid sha256/],
  ]) {
    const { run, generated } = release(t, version, sums);
    const result = run();
    assert.equal(result.status, 1);
    assert.match(result.stderr, error);
    assert.equal(generated(), false);
  }
});
