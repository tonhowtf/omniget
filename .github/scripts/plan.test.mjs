import assert from "node:assert/strict";
import test from "node:test";
import { plan, rustJobs } from "./plan.mjs";

const linux = ["ubuntu-22.04"];
const all = [...linux, "windows-latest", "macos-latest"];
const full = { platforms: all, desktop: true, mobile: true };
const desktop = { platforms: linux, desktop: true, mobile: false };

test("missing or empty diff and workflow edits run every check", () => {
  for (const files of [null, [], [".github/workflows/ci.yml"], [".github/scripts/plan.mjs"], ["rust-toolchain.toml"]]) {
    assert.deepEqual(plan(files), full);
  }
});

test("desktop builds and their inputs still run the native suite", () => {
  for (const path of ["src/lib/i18n/en.json", "src-tauri/src/main.rs", "src-tauri/spec.md",
    "browser-extension/chrome/manifest.json", "static/remote/app.js", "src/routes/+page.svelte", "unknown"]) {
    assert.deepEqual(plan([path]), desktop);
  }
  for (const path of ["src-tauri/.cargo/config.toml", "src-tauri/clippy-baseline.win32.json",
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

test("macOS runs lint with smoke while Linux and Windows use dedicated lint jobs", () => {
  const jobs = rustJobs(all);
  assert.deepEqual(jobs, [
    { platform: "ubuntu-22.04", task: "test" },
    { platform: "ubuntu-22.04", task: "lint" },
    { platform: "windows-latest", task: "test" },
    { platform: "windows-latest", task: "lint" },
    { platform: "macos-latest", task: "test" },
  ]);
  assert.deepEqual(rustJobs(linux), jobs.slice(0, 2));
});
