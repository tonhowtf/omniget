import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { test } from "node:test";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { verifyUpdaterSignature } from "./updater-signature.mjs";

const { privateKey, publicKey } = generateKeyPairSync("ed25519");
const id = Buffer.from("test-key");
const encode = (value) => Buffer.from(value).toString("base64");
const packet = (tag, body, keyId = id) => encode(Buffer.concat([Buffer.from(tag), keyId, body]));
const key = encode("untrusted comment: public key\n" + packet("Ed", publicKey.export({ type: "spki", format: "der" }).subarray(-32)) + "\n");
const file = Buffer.from("updater fixture");
const signature = sign(null, createHash("blake2b512").update(file).digest(), privateKey);
const comment = "timestamp:123";
const proof = sign(null, Buffer.concat([signature, Buffer.from(comment)]), privateKey);
const fixture = (keyId = id, text = comment) =>
  encode(["untrusted comment: fixture", packet("ED", signature, keyId), "trusted comment: " + text, encode(proof), ""].join("\n"));

test("accepts a matching Tauri updater bundle and trusted comment", () => {
  verifyUpdaterSignature(key, fixture(), () => file);
});

test("rejects a different signer before loading the bundle", () => {
  assert.throws(() => verifyUpdaterSignature(key, fixture(Buffer.from("wrong-id")), () => assert.fail()), /key mismatch/);
});

test("rejects changed bundles, changed comments and missing signatures", () => {
  assert.throws(() => verifyUpdaterSignature(key, fixture(), () => Buffer.from("different")), /invalid bundle/);
  assert.throws(() => verifyUpdaterSignature(key, fixture(id, "modified"), () => file), /invalid trusted comment/);
  assert.throws(() => verifyUpdaterSignature(key, "", () => file), /malformed/);
});

test("malformed envelopes cannot hide additional key or signature lines", () => {
  const append = (value) => encode(Buffer.from(value, "base64").toString() + "extra\n");
  assert.throws(() => verifyUpdaterSignature(append(key), fixture(), () => file), /malformed/);
  assert.throws(() => verifyUpdaterSignature(key, append(fixture()), () => file), /malformed/);
});

test("release assembly rejects a mismatched signer before writing latest.json", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "omniget-updater-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
  const bundle = join(dir, `omniget_${version}_amd64.AppImage`);
  writeFileSync(bundle, file);
  writeFileSync(`${bundle}.sig`, fixture());
  const script = fileURLToPath(new URL("./make-latest-json.mjs", import.meta.url));
  const result = spawnSync(process.execPath, [script, dir], { encoding: "utf8" });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /key mismatch/);
  assert.equal(existsSync(join(dir, "latest.json")), false);
});

test("release assembly requires a verified signature for the Windows MSI target", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "omniget-msi-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
  const bundle = join(dir, `omniget_${version}_x64_en-US.msi`);
  const run = () => spawnSync(process.execPath, [
    fileURLToPath(new URL("./make-latest-json.mjs", import.meta.url)), dir,
  ], { encoding: "utf8" });
  writeFileSync(bundle, file);
  assert.match(run().stderr, /missing updater signature/);
  writeFileSync(`${bundle}.sig`, fixture());
  assert.match(run().stderr, /key mismatch/);
  assert.equal(existsSync(join(dir, "latest.json")), false);
});
