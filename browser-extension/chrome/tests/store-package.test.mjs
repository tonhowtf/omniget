import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const script = new URL("../scripts/package.mjs", import.meta.url).pathname;

test("the store package drops permissions the store would reject", () => {
  const dir = mkdtempSync(join(tmpdir(), "omniget-store-"));
  try {
    const zip = join(dir, "store.zip");
    execFileSync(process.execPath, [script, "--store", "--output", zip], { stdio: "ignore" });
    const manifest = JSON.parse(execFileSync("unzip", ["-p", zip, "manifest.json"], { encoding: "utf8" }));
    assert.equal(manifest.permissions.includes("alarms"), false);
    assert.equal("key" in manifest, false);
    assert.equal(manifest.host_permissions.some((p) => p.includes("youtube")), false);
    const popupHtml = execFileSync("unzip", ["-p", zip, "popup/popup.html"], { encoding: "utf8" });
    assert.equal(popupHtml.includes("h264-toggle"), false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("the app carries every part of the extension except its development files", () => {
  const config = JSON.parse(readFileSync(new URL("../../../src-tauri/tauri.conf.json", import.meta.url), "utf8"));
  const source = "../browser-extension/chrome/";
  const carried = Object.entries(config.bundle.resources).filter(([from]) => from.startsWith(source));
  for (const [from, to] of carried) assert.equal(`../${to}`, from);
  const parts = carried.map(([from]) => from.slice(source.length).replace(/\/$/, ""));
  const useful = readdirSync(new URL("..", import.meta.url)).filter(
    (name) => !name.startsWith(".") && !["tests", "scripts", "package.json"].includes(name),
  );
  assert.deepEqual(parts.sort(), useful.sort());
});
