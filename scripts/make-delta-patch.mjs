#!/usr/bin/env node
import { createHash } from "node:crypto";
import { existsSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { spawnSync } from "node:child_process";

const args = process.argv.slice(2);
const flag = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};

const oldFile = flag("--old");
const newFile = flag("--new");
const outDir = flag("--out-dir");
const fromVersion = flag("--from-version");
const toVersion = flag("--to-version");
const platform = flag("--platform");

if (!oldFile || !newFile || !outDir || !fromVersion || !toVersion || !platform) {
  console.error(
    "usage: make-delta-patch.mjs --old <file> --new <file> --out-dir <dir> --from-version <v> --to-version <v> --platform <id>",
  );
  process.exit(1);
}
if (!existsSync(oldFile) || !existsSync(newFile)) {
  console.error("missing --old or --new file");
  process.exit(1);
}

const sha256 = (p) => createHash("sha256").update(readFileSync(p)).digest("hex");
const fromSha = sha256(oldFile);
const toSha = sha256(newFile);
const fromSize = statSync(oldFile).size;
const toSize = statSync(newFile).size;

const patchName = `${basename(newFile)}.from-${fromVersion}.omnidelta`;
const patchPath = join(outDir, patchName);

const res = spawnSync(
  "zstd",
  ["-19", "--long=27", `--patch-from=${oldFile}`, "-f", newFile, "-o", patchPath],
  { stdio: "inherit" },
);
if (res.status !== 0) {
  console.error("zstd --patch-from failed (is zstd installed?)");
  process.exit(res.status ?? 1);
}

const patchSize = statSync(patchPath).size;
const patchSha = sha256(patchPath);
const meta = {
  algorithm: "zstd-patch-from-v1",
  platform,
  from_version: fromVersion,
  to_version: toVersion,
  from_sha256: fromSha,
  to_sha256: toSha,
  from_size: fromSize,
  to_size: toSize,
  patch_file: patchName,
  patch_size: patchSize,
  patch_sha256: patchSha,
};

writeFileSync(`${patchPath}.json`, JSON.stringify(meta, null, 2) + "\n");
const ratio = ((patchSize / Math.max(1, toSize)) * 100).toFixed(1);
console.log(`delta: ${patchName} (${patchSize} bytes, ${ratio}% of full ${toSize} bytes)`);
