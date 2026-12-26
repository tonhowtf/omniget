import { execFileSync } from "node:child_process";
import { appendFileSync } from "node:fs";

const linux = ["ubuntu-22.04"];
const all = [...linux, "windows-latest", "macos-latest"];
const full = { platforms: all, desktop: true, mobile: true };
const workflow = /^(\.github\/(scripts\/|workflows\/ci\.yml$)|rust-toolchain\.toml$)/;
const build = /(^|\/)Cargo\.(toml|lock)$|^(package\.json|pnpm-lock\.yaml|\.github\/workflows\/release\.yml)$|^src-tauri\/(tauri[^/]*\.conf\.json|build\.rs|Entitlements\.plist|Info\.plist|capabilities\/|\.cargo\/|icons\/|clippy-baseline\.(darwin|linux|win32)\.json$)/;
const native = /^(?:scripts\/(?:smoke-test|clippy-baseline|cargo-env)\.mjs$|src-tauri\/(?:windows-app-manifest\.xml$|windows\/|(?:[^/]+\/)*(?:windows|macos)\.rs$))/;
const platformCore = /^src-tauri\/omniget-core\/src\/core\/(?:desktop\/|dependencies\/|engine_files\/|(?:dependencies|engine_files)\.rs$)/;
const bundled = /^browser-extension\/(?:firefox\/|chrome\/(?:manifest\.json$|(?:_locales|icons|pages|popup|src)\/))/;
const independent = /^(README(?:\.[\w-]+)?\.md|src\/[^\r\n]+\.test\.ts|browser-extension\/chrome\/tests\/[^\r\n]+\.test\.mjs)$/;

export function plan(files) {
  if (!files?.length || files.some((path) => workflow.test(path))) return full;
  const other = files.filter((path) => !path.startsWith("mobile/"));
  return {
    platforms: other.some((path) => build.test(path) || native.test(path) || platformCore.test(path) || bundled.test(path)) ? all : linux,
    desktop: other.some((path) => !independent.test(path)),
    mobile: other.length !== files.length,
  };
}

export function rustJobs(platforms) {
  return platforms.flatMap((platform) => {
    const tasks = platform === "macos-latest" ? ["both"] : ["test", "lint"];
    return tasks.map((task) => ({ platform, task }));
  });
}

function changes() {
  const git = process.platform === "win32" ? "C:/Program Files/Git/cmd/git.exe" : "/usr/bin/git";
  let base = "HEAD^1";
  try {
    if (process.env.EVENT === "push") {
      base = process.env.BEFORE;
      if (!/^[0-9a-f]{40}$/.test(base)) return null;
      execFileSync(git, ["fetch", "--quiet", "--depth=1", "origin", base]);
    }
    return execFileSync(git, ["diff", "--no-renames", "--name-only", "-z", base, "HEAD"], {
      encoding: "utf8",
    }).split("\0").filter(Boolean);
  } catch {
    console.warn("Could not determine the full diff. Running all checks.");
    return null;
  }
}

if (import.meta.main) {
  const result = process.env.EVENT === "workflow_dispatch"
    ? { ...full, platforms: process.env.ALL === "false" ? linux : all }
    : plan(changes());
  for (const [name, value] of Object.entries({ ...result, rust: rustJobs(result.platforms) })) {
    const line = name + "=" + JSON.stringify(value);
    console.log(line);
    appendFileSync(process.env.GITHUB_OUTPUT, line + "\n");
  }
}
