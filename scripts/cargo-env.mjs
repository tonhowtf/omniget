import { spawnSync } from "node:child_process";
import { existsSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const sharedTargetDir = join(homedir(), ".cache", "omniget", "target");

const repoRoot = resolve(fileURLToPath(new URL(".", import.meta.url)), "..");

function isLinkedWorktree() {
  const dotGit = join(repoRoot, ".git");
  return existsSync(dotGit) && statSync(dotGit).isFile();
}

export function has(cmd, args = ["--version"]) {
  return spawnSync(cmd, args, { stdio: "ignore", shell: process.platform === "win32" }).status === 0;
}

export function cargoEnv(base = process.env) {
  const env = { ...base };
  if (!env.RUSTC_WRAPPER && has("sccache")) env.RUSTC_WRAPPER = "sccache";
  // WHY: main checkout shares src-tauri/target with cargo, tauri dev, and dev:app; only linked git worktrees use the shared cache by default.
  const wantShared =
    env.OMNIGET_SHARED_TARGET === "1" ||
    (env.OMNIGET_SHARED_TARGET !== "0" && isLinkedWorktree());
  if (!env.CARGO_TARGET_DIR && wantShared) env.CARGO_TARGET_DIR = sharedTargetDir;
  return env;
}

export function cargoEnvSummary(env) {
  const target = !env.CARGO_TARGET_DIR
    ? ""
    : env.CARGO_TARGET_DIR === sharedTargetDir
      ? ` target=${sharedTargetDir}`
      : " target=custom";
  return `${env.RUSTC_WRAPPER ? " (sccache)" : ""}${target}`;
}
