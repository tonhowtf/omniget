#!/usr/bin/env node
import { spawn, spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { cargoEnv, cargoEnvSummary, has } from "./cargo-env.mjs";

const root = resolve(fileURLToPath(new URL(".", import.meta.url)), "..");
const tauriDir = join(root, "src-tauri");
const isWindows = process.platform === "win32";

const USAGE = `Usage: node scripts/verify.mjs [options]

Run the OmniGet verification suite (Rust, web, IPC, i18n, docs, versions, extension, plugin).

Options:
  --changed    Only run checks for areas touched since merge-base with main
  --fix        Run \`cargo fmt --all\` before verification (skips redundant fmt --check)
  --json       Print a single machine-readable JSON summary on stdout
  --serial     Run checks one at a time and limit test workers on low-memory machines
  -h, --help   Show this help message`;

const argv = process.argv.slice(2);
if (argv.includes("--help") || argv.includes("-h")) {
  console.log(USAGE);
  process.exit(0);
}
const onlyChanged = argv.includes("--changed");
const serial = argv.includes("--serial");
const fix = argv.includes("--fix");
const asJson = argv.includes("--json");
const log = (...args) => {
  if (!asJson) console.log(...args);
};

const env = cargoEnv();
// WHY: git exports GIT_DIR and friends to hooks, and tests that create repositories would write to this one.
for (const key of Object.keys(env)) if (/^GIT_(?!SSH|ASKPASS|TERMINAL_PROMPT)/.test(key)) delete env[key];
if (serial) {
  env.CARGO_BUILD_JOBS ??= "2";
  env.NEXTEST_TEST_THREADS ??= "2";
  env.RUST_TEST_THREADS ??= "2";
}
const scripts = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).scripts ?? {};

function git(args) {
  const r = spawnSync("git", args, { cwd: root, encoding: "utf8" });
  return r.status === 0 ? r.stdout : null;
}

function changedFiles() {
  let base = null;
  for (const ref of ["main", "origin/main"]) {
    base = git(["merge-base", "HEAD", ref])?.trim();
    if (base) break;
  }
  if (!base) return null;
  const tracked = git(["diff", "--name-only", "--no-renames", base]);
  const untracked = git(["ls-files", "--others", "--exclude-standard"]);
  if (tracked === null || untracked === null) return null;
  return [...new Set(`${tracked}\n${untracked}`.split("\n").map((f) => f.trim()).filter(Boolean))];
}

const WEB_FILES = [
  /^src\//,
  /^static\//,
  /^package\.json$/,
  /^pnpm-lock\.yaml$/,
  /^pnpm-workspace\.yaml$/,
  /^(svelte|vite|vitest)\.config\.[cm]?[jt]s$/,
  /^tsconfig[^/]*\.json$/,
  /^scripts\/check-i18n\.js$/,
  /^scripts\/i18n-scan\.mjs$/,
];
const areas = {
  rust: (f) =>
    f.startsWith("src-tauri/") ||
    f === "rust-toolchain.toml" ||
    f === "rustfmt.toml" ||
    f === "scripts/cargo-env.mjs" ||
    f === "scripts/clippy-baseline.mjs",
  web: (f) => WEB_FILES.some((re) => re.test(f)),
  ipc: (f) =>
    f.startsWith("src/") ||
    f.startsWith("src-tauri/src/") ||
    f.startsWith("src-tauri/crates/") ||
    f.startsWith("src-tauri/omniget-core/") ||
    f === "scripts/check-ipc.mjs" ||
    f === "scripts/check-ipc.test.mjs" ||
    f === "scripts/ipc-allowlist.json",
  docs: (f) =>
    f.endsWith("AGENTS.md") ||
    f.endsWith("CLAUDE.md") ||
    f === "ARCHITECTURE.md" ||
    f.startsWith("docs/agents/") ||
    f === "scripts/check-agent-docs.mjs",
  versions: (f) =>
    f === "package.json" ||
    f === "pnpm-lock.yaml" ||
    f === "src-tauri/Cargo.toml" ||
    f === "src-tauri/Cargo.lock" ||
    f === "src-tauri/tauri.conf.json" ||
    f === "scripts/check-release.mjs" ||
    f === "src-tauri/omniget-cli/Cargo.toml" ||
    f === "src-tauri/omniget-cli/mcpb/manifest.json" ||
    f === "src/lib/stores/changelog-store.svelte.ts" ||
    f === "flatpak/wtf.tonho.omniget.metainfo.xml" ||
    f === "package-lock.json" ||
    f === "server.json" ||
    f === "CHANGELOG.md" ||
    f === "scripts/check-tauri-versions.mjs",
  extension: (f) => f.startsWith("browser-extension/") || f === "scripts/test-extension.mjs",
  plugin: (f) => f.startsWith("claude-plugin/"),
};

let touched = null;
if (onlyChanged) {
  const files = changedFiles();
  if (files === null) {
    log("[verify] could not find the merge-base with main; running everything");
  } else {
    touched = Object.fromEntries(Object.entries(areas).map(([k, test]) => [k, files.some(test)]));
    const hit = Object.keys(touched).filter((k) => touched[k]);
    log(`[verify] ${files.length} changed file(s); areas: ${hit.length ? hit.join(", ") : "none"}`);
  }
}
const wants = (area) => touched === null || touched[area];

const results = [];

function record(label, ok, secs, out = "", note = "") {
  const r = { label, status: ok ? "ok" : "FAIL", secs, out, note };
  results.push(r);
  log(`[verify] ${r.status.padEnd(4)} ${label} (${secs}s)${note ? ` ${note}` : ""}`);
  return r;
}

function skip(label, why) {
  results.push({ label, status: "skip", secs: "", out: "", note: why });
}

function exec(cmd, args, cwd = root) {
  const started = Date.now();
  const useShell = isWindows && cmd === "pnpm";
  return new Promise((done) => {
    // WHY: pnpm is a .cmd shim on Windows, which spawn only finds through a shell.
    const child = spawn(cmd, args, { cwd, env, stdio: ["ignore", "pipe", "pipe"], shell: useShell });
    let out = "";
    child.stdout.on("data", (d) => (out += d));
    child.stderr.on("data", (d) => (out += d));
    child.on("error", (e) => (out += `\n${e.message}`));
    child.on("close", (code) => done({ ok: code === 0, secs: ((Date.now() - started) / 1000).toFixed(1), out }));
  });
}

let lastCheck = Promise.resolve();
async function check(label, cmd, args, cwd) {
  const run = () => exec(cmd, args, cwd);
  const pending = serial ? (lastCheck = lastCheck.then(run)) : run();
  const r = await pending;
  return record(label, r.ok, r.secs, r.out);
}

function nodeCheck(label, scriptArgs) {
  return check(label, process.execPath, scriptArgs, root);
}

async function rustChain() {
  if (!wants("rust")) {
    for (const l of ["cargo fmt", "clippy baseline", "cargo test", "cargo machete"]) {
      skip(l, "no Rust changes");
    }
    return;
  }

  const parallelJobs = [];
  if (fix) {
    await check("cargo fmt (fix)", "cargo", ["fmt", "--all"], tauriDir);
  } else {
    parallelJobs.push(check("cargo fmt", "cargo", ["fmt", "--all", "--", "--check"], tauriDir));
  }

  const cargoSerial = (async () => {
    // WHY: clippy-baseline already runs `cargo clippy --workspace --all-targets` and fails on compile errors or warning regressions.
    await nodeCheck("clippy baseline", [join("scripts", "clippy-baseline.mjs"), "--check"]);
    if (has("cargo-nextest")) {
      await check("cargo nextest", "cargo", ["nextest", "run", "--workspace", "--no-fail-fast"], tauriDir);
    } else {
      await check("cargo test", "cargo", ["test", "--workspace", "--no-fail-fast"], tauriDir);
    }
    if (has("cargo-machete")) {
      await check(
        "cargo machete",
        "cargo",
        [
          "machete",
          "--with-metadata",
          "--skip-target-dir",
          "./Cargo.toml",
          "omniget-core",
          "omniget-cli",
          "omniget-atlas",
          "omniworld-server",
          "omniget-phonechat",
          "crates",
        ],
        tauriDir,
      );
    } else if (process.env.CI) {
      record("cargo machete", false, "0.0", "cargo-machete binary is required in CI");
    } else {
      skip("cargo machete", "cargo-machete not installed locally");
    }
  })();

  await Promise.all([cargoSerial, ...parallelJobs]);
}

function webChecks() {
  if (!wants("web")) {
    for (const l of ["pnpm check", "pnpm test", "check:i18n"]) skip(l, "no web changes");
    return [];
  }
  return [
    check("pnpm check", "pnpm", ["-s", "check"]),
    check("pnpm test", "pnpm", ["-s", "test", ...(serial ? ["--maxWorkers=1"] : [])]),
    nodeCheck("check:i18n", [join("scripts", "check-i18n.js"), "--strict"]),
  ];
}

function extraChecks() {
  const jobs = [nodeCheck("test:updater", [
    "--test",
    join("scripts", "updater-signature.test.mjs"),
    join("scripts", "release", "legacy-manifest.test.mjs"),
    join("scripts", "lib", "crate-counts.test.mjs"),
    join("scripts", "lib", "content-policy.test.mjs"),
    join("scripts", "package-mcpb.test.mjs"),
    join("scripts", "package-manifests.test.mjs"),
    join("scripts", "winget-manifest.test.mjs"),
    join("scripts", "release", "sign-updater.test.mjs"),
    join("scripts", "release", "windows-hooks.test.mjs"),
    join("scripts", "release", "appimage-update.test.mjs"),
    join("scripts", "dev", "session.test.mjs"),
  ])];
  if (wants("ipc")) {
    jobs.push(nodeCheck("check:ipc", [join("scripts", "check-ipc.mjs")]));
    jobs.push(nodeCheck("check:ipc:test", ["--test", join("scripts", "check-ipc.test.mjs")]));
  } else {
    skip("check:ipc", "no IPC-relevant changes");
  }

  if (wants("docs")) {
    jobs.push(nodeCheck("check:agent-docs", [join("scripts", "check-agent-docs.mjs")]));
  } else {
    skip("check:agent-docs", "no agent-doc changes");
  }

  if (wants("versions")) {
    jobs.push(nodeCheck("check:release", [join("scripts", "check-release.mjs")]));
    jobs.push(nodeCheck("check:tauri-versions", [join("scripts", "check-tauri-versions.mjs")]));
  } else {
    skip("check:release", "no version-file changes");
    skip("check:tauri-versions", "no version-file changes");
  }

  if (scripts["test:extension"]) {
    if (wants("extension")) jobs.push(nodeCheck("test:extension", [join("scripts", "test-extension.mjs"), ...(serial ? ["--test-concurrency=1"] : [])]));
    else skip("test:extension", "no browser-extension/ changes");
  }

  if (scripts["test:plugin"]) {
    if (wants("plugin")) jobs.push(check("pnpm test:plugin", "pnpm", ["-s", "test:plugin"]));
    else skip("pnpm test:plugin", "no claude-plugin/ changes");
  }

  return jobs;
}

const started = Date.now();
await Promise.all([rustChain(), ...webChecks(), ...extraChecks()]);

function digest(out) {
  const lines = out.replace(/\x1b\[[0-9;]*m/g, "").trimEnd().split("\n");
  const blocks = [];
  for (let i = 0; i < lines.length; i++) {
    if (lines[i] !== "failures:" || lines[i + 1] !== "") continue;
    const end = lines.findIndex((l, j) => j > i && l.startsWith("test result: FAILED"));
    const stop = end < 0 ? lines.length : end + 1;
    blocks.push(lines.slice(i, Math.min(stop, i + 200)).join("\n"));
    i = stop - 1;
  }
  const tail = lines.slice(-(blocks.length ? 15 : 80)).join("\n");
  return blocks.length ? `${blocks.join("\n\n")}\n...\n${tail}` : tail;
}

const failed = results.filter((r) => r.status === "FAIL");
const order = (r) => ({ FAIL: 0, ok: 1, skip: 2 })[r.status];
results.sort((a, b) => order(a) - order(b));
const totalSecs = Number(((Date.now() - started) / 1000).toFixed(1));

if (asJson) {
  const summary = {
    ok: failed.length === 0,
    secs: totalSecs,
    results: results.map((r) => ({
      label: r.label,
      status: r.status,
      secs: r.secs ? Number(r.secs) : null,
      note: r.note || undefined,
      ...(r.status === "FAIL" ? { digest: digest(r.out) } : {}),
    })),
  };
  console.log(JSON.stringify(summary, null, 2));
} else {
  for (const r of failed) console.log(`\n── ${r.label} failed ──\n${digest(r.out)}`);
  const w = Math.max(5, ...results.map((r) => r.label.length));
  console.log(`\n${"check".padEnd(w)}  status  seconds`);
  console.log(`${"-".repeat(w)}  ------  -------`);
  for (const r of results) {
    console.log(`${r.label.padEnd(w)}  ${r.status.padEnd(6)}  ${String(r.secs).padStart(7)}${r.note ? `  ${r.note}` : ""}`);
  }
  const ran = results.filter((r) => r.status !== "skip").length;
  console.log(
    `\n${failed.length ? `${failed.length} of ${ran} failed` : ran ? `all ${ran} passed` : "nothing to check"}` +
      ` in ${totalSecs.toFixed(1)}s${cargoEnvSummary(env)}`,
  );
}
process.exit(failed.length ? 1 : 0);
