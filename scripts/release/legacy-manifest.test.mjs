import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { verifyUpdaterSignature } from "../updater-signature.mjs";
import { legacyManifest } from "./legacy-manifest.mjs";
import { updates } from "./sign-updater.mjs";

const encode = (value) => Buffer.from(value).toString("base64");

function signer(id) {
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  const packet = (tag, body) => encode(Buffer.concat([Buffer.from(tag), Buffer.from(id), body]));
  const raw = publicKey.export({ type: "spki", format: "der" }).subarray(-32);
  return {
    pubkey: encode(`untrusted comment: public key\n${packet("Ed", raw)}\n`),
    sign(file) {
      const proof = sign(null, createHash("blake2b512").update(readFileSync(file)).digest(), privateKey);
      const global = sign(null, Buffer.concat([proof, Buffer.from("t")]), privateKey);
      return encode(`untrusted comment: t\n${packet("ED", proof)}\ntrusted comment: t\n${encode(global)}\n`);
    },
  };
}

function release(t) {
  const dir = mkdtempSync(join(tmpdir(), "omniget-legacy-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const suffix of Object.values(updates)) writeFileSync(join(dir, `omniget_1.2.3_${suffix}`), suffix);
  return dir;
}

test("the GitHub manifest carries only signatures of the first key", (t) => {
  const dir = release(t);
  const [first, current] = [signer("first-id"), signer("newer-id")];
  const manifest = legacyManifest({ dir, version: "1.2.3", notes: "n", ...first });
  assert.deepEqual(Object.keys(manifest.platforms), Object.keys(updates));
  for (const [platform, suffix] of Object.entries(updates)) {
    const { signature, url } = manifest.platforms[platform];
    const name = `omniget_1.2.3_${suffix}`;
    assert.equal(url, `https://github.com/tonhowtf/omniget/releases/download/v1.2.3/${name}`);
    const bytes = () => readFileSync(join(dir, name));
    verifyUpdaterSignature(first.pubkey, signature, bytes);
    assert.throws(() => verifyUpdaterSignature(current.pubkey, signature, bytes), /key mismatch/);
  }
  assert.throws(
    () => legacyManifest({ dir, version: "1.2.3", notes: "n", sign: current.sign, pubkey: first.pubkey }),
    /key mismatch/,
  );
});

test("a missing first key stops the release with the reason", () => {
  const script = fileURLToPath(new URL("./legacy-manifest.mjs", import.meta.url));
  const run = spawnSync(process.execPath, [script, "a", "b", "c"], {
    env: { ...process.env, TAURI_SIGNING_PRIVATE_KEY: "" }, encoding: "utf8",
  });
  assert.equal(run.status, 1);
  assert.match(run.stderr, /0\.10\.1 cannot update/);
});
