import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { plan, rustJobs } from "./plan.mjs";

const linux = ["ubuntu-22.04"];
const all = [...linux, "windows-latest", "macos-latest"];
const full = { platforms: all, desktop: true, mobile: true };
const desktop = { platforms: linux, desktop: true, mobile: false };

test("missing or empty diff, CI workflow and planner edits run every check", () => {
  for (const files of [null, [], [".github/workflows/ci.yml"], [".github/scripts/plan.mjs"], ["rust-toolchain.toml"]]) {
    assert.deepEqual(plan(files), full);
  }
});

test("desktop builds and their inputs still run the native suite", () => {
  for (const path of ["src/lib/i18n/en.json", "src-tauri/src/main.rs", "src-tauri/spec.md",
    "browser-extension/chrome/scripts/package.mjs", "static/remote/app.js", "src/routes/+page.svelte", "unknown"]) {
    assert.deepEqual(plan([path]), desktop);
  }
  for (const path of ["src-tauri/.cargo/config.toml", "src-tauri/clippy-baseline.win32.json",
    "scripts/smoke-test.mjs", "scripts/clippy-baseline.mjs", "scripts/cargo-env.mjs",
    "src-tauri/windows-app-manifest.xml", "src-tauri/windows/hooks.nsh",
    "src-tauri/omniget-core/src/core/desktop/macos.rs", "src-tauri/omniget-core/src/core/desktop/windows.rs",
    "src-tauri/omniget-core/src/core/engine_files/macho.rs", "src-tauri/omniget-core/src/core/desktop/mod.rs",
    "src-tauri/omniget-core/src/core/engine_files.rs", "src-tauri/omniget-core/src/core/dependencies.rs",
    "src-tauri/omniget-core/src/core/dependencies/windows_ffmpeg.rs",
    "browser-extension/chrome/manifest.json", "browser-extension/chrome/pages/options.js", "browser-extension/firefox/manifest.json",
    "src-tauri/icons/icon.icns", "src-tauri/crates/x/Cargo.toml", "src-tauri/Cargo.lock", "pnpm-lock.yaml", "package.json", ".github/workflows/release.yml"]) {
    assert.deepEqual(plan([path]), { ...desktop, platforms: all });
  }
});

test("only known independent files can omit desktop builds", () => {
  assert.deepEqual(plan(["README.md", "src/lib/a.test.ts"]), { ...desktop, desktop: false });
  assert.deepEqual(plan(["mobile/Cargo.lock", "README.md"]), { platforms: linux, desktop: false, mobile: true });
  assert.deepEqual(plan(["mobile/Cargo.toml", "src-tauri/Cargo.toml"]), full);
  assert.deepEqual(plan(["mobile/Cargo.lock", "src/a.ts"]), { ...desktop, mobile: true });
  assert.deepEqual(plan(["README.md\nsrc/main.rs"]), desktop);
});

test("macOS shares a runner for lint and test while Linux and Windows split", () => {
  const jobs = rustJobs(all);
  assert.deepEqual(jobs, [
    { platform: "ubuntu-22.04", task: "test" },
    { platform: "ubuntu-22.04", task: "lint" },
    { platform: "windows-latest", task: "test" },
    { platform: "windows-latest", task: "lint" },
    { platform: "macos-latest", task: "both" },
  ]);
  assert.deepEqual(rustJobs(linux), jobs.slice(0, 2));
});

test("Git planning preserves both sides of renames, unusual paths and missing parents", (t) => {
  const cwd = mkdtempSync(join(tmpdir(), "plan-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const env = { ...process.env, EVENT: "pull_request", GITHUB_OUTPUT: join(cwd, "plan.out") };
  const local = execFileSync("git", ["rev-parse", "--local-env-vars"], { encoding: "utf8" });
  for (const key of local.trim().split(/\s+/)) delete env[key];
  const run = (cmd, ...args) => execFileSync(cmd, args, { cwd, env, encoding: "utf8", stdio: "pipe" });
  const planFile = fileURLToPath(new URL("./plan.mjs", import.meta.url));
  function planned() {
    const lines = run(process.execPath, planFile).trim().split("\n");
    const outputs = Object.fromEntries(lines.map((line) => line.split("=")));
    return [JSON.parse(outputs.platforms), JSON.parse(outputs.desktop), JSON.parse(outputs.mobile)];
  }
  function commit() {
    run("git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-sm", "test: fixture");
  }
  run("git", "init", "-q");
  writeFileSync(join(cwd, "app.ts"), "app");
  run("git", "add", "app.ts");
  commit();
  assert.deepEqual(planned(), [all, true, true]);
  mkdirSync(join(cwd, "mobile"));
  renameSync(join(cwd, "app.ts"), join(cwd, "mobile", "app.ts"));
  run("git", "add", "-A", "app.ts", "mobile");
  commit();
  assert.deepEqual(planned(), [linux, true, true]);
  if (process.platform === "win32") return;
  const path = "mobile/a\napp.ts";
  writeFileSync(join(cwd, path), "mobile");
  run("git", "add", path);
  commit();
  env.PATH = cwd;
  assert.deepEqual(planned(), [linux, false, true]);
});
