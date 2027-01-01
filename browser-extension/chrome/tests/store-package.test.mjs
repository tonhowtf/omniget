import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { inflateRawSync } from "node:zlib";

const script = fileURLToPath(new URL("../scripts/package.mjs", import.meta.url));

function readZipEntry(zip, wanted) {
  const bytes = readFileSync(zip);
  const end = bytes.lastIndexOf(Buffer.from("PK\x05\x06", "latin1"));
  assert.notEqual(end, -1, "the package is not a zip");
  let at = bytes.readUInt32LE(end + 16);
  for (let left = bytes.readUInt16LE(end + 10); left > 0; left--) {
    const nameLength = bytes.readUInt16LE(at + 28);
    const name = bytes.toString("utf8", at + 46, at + 46 + nameLength);
    if (name === wanted) {
      const local = bytes.readUInt32LE(at + 42);
      const start = local + 30 + bytes.readUInt16LE(local + 26) + bytes.readUInt16LE(local + 28);
      return inflateRawSync(bytes.subarray(start, start + bytes.readUInt32LE(at + 20))).toString("utf8");
    }
    at += 46 + nameLength + bytes.readUInt16LE(at + 30) + bytes.readUInt16LE(at + 32);
  }
  assert.fail(`${wanted} is not in the package`);
}

test("the store package drops permissions the store would reject", () => {
  const dir = mkdtempSync(join(tmpdir(), "omniget-store-"));
  try {
    const zip = join(dir, "store.zip");
    execFileSync(process.execPath, [script, "--store", "--output", zip], { stdio: "ignore" });
    const manifest = JSON.parse(readZipEntry(zip, "manifest.json"));
    assert.equal(manifest.permissions.includes("alarms"), false);
    assert.equal("key" in manifest, false);
    assert.equal(manifest.host_permissions.some((p) => p.includes("youtube")), false);
    const popupHtml = readZipEntry(zip, "popup/popup.html");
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
