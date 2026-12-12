import { createHash, createPublicKey, verify } from "node:crypto";
import { readFileSync } from "node:fs";

function decode(value) {
  if (typeof value !== "string" || !value || Buffer.from(value, "base64").toString("base64") !== value) {
    throw new Error("malformed updater signature or public key");
  }
  return Buffer.from(value, "base64");
}

export function verifyUpdaterSignature(pubkey, signature, readBundle) {
  const keyLines = decode(pubkey).toString().trimEnd().split(/\r?\n/);
  const sigLines = decode(signature).toString().trimEnd().split(/\r?\n/);
  if (keyLines.length !== 2 || sigLines.length !== 4 ||
      !keyLines[0].startsWith("untrusted comment: ") || !sigLines[0].startsWith("untrusted comment: ")) {
    throw new Error("malformed updater signature or public key");
  }
  const [, rawKey] = keyLines;
  const [, rawSig, trusted, globalSig] = sigLines;
  const key = decode(rawKey);
  const sig = decode(rawSig);
  const prefix = "trusted comment: ";
  if (key.length !== 42 || key.toString("ascii", 0, 2) !== "Ed" ||
      sig.length !== 74 || sig.toString("ascii", 0, 2) !== "ED" || !trusted?.startsWith(prefix)) {
    throw new Error("malformed updater signature or public key");
  }
  if (!key.subarray(2, 10).equals(sig.subarray(2, 10))) {
    throw new Error("updater key mismatch: sign with the key matching plugins.updater.pubkey");
  }
  const publicKey = createPublicKey({
    key: { kty: "OKP", crv: "Ed25519", x: key.subarray(10).toString("base64url") },
    format: "jwk",
  });
  const proof = Buffer.concat([sig.subarray(10), Buffer.from(trusted.slice(prefix.length))]);
  if (!verify(null, proof, publicKey, decode(globalSig))) throw new Error("invalid trusted comment");
  const digest = createHash("blake2b512").update(readBundle()).digest();
  if (!verify(null, digest, publicKey, sig.subarray(10))) throw new Error("invalid bundle signature");
}

export function verifyUpdaterFile(path, signature) {
  const config = new URL("../src-tauri/tauri.conf.json", import.meta.url);
  const { plugins } = JSON.parse(readFileSync(config, "utf8"));
  try {
    verifyUpdaterSignature(plugins.updater.pubkey, signature, () => readFileSync(path));
  } catch (error) {
    throw new Error(`${path}: ${error.message}`, { cause: error });
  }
}
