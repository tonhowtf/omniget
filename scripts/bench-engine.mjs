#!/usr/bin/env node

import { spawnSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const APP_DIR = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SRC_TAURI = resolve(APP_DIR, "src-tauri");

const argv = process.argv.slice(2);
let runs = "3";
let scenarios = "";
let outPath = "";
let skipResp = false;

for (let i = 0; i < argv.length; i++) {
  const a = argv[i];
  if (a === "--runs" && argv[i + 1]) {
    runs = argv[++i];
  } else if (a === "--scenarios" && argv[i + 1]) {
    scenarios = argv[++i];
  } else if (a === "--out" && argv[i + 1]) {
    outPath = argv[++i];
  } else if (a === "--skip-responsiveness") {
    skipResp = true;
  }
}

const env = {
  ...process.env,
  CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS || "2",
  RUSTC_WRAPPER: process.env.RUSTC_WRAPPER ?? "",
  NO_PROXY: process.env.NO_PROXY || "127.0.0.1,localhost,::1",
  no_proxy: process.env.no_proxy || "127.0.0.1,localhost,::1",
  OMNIGET_BENCH_RUNS: runs,
};
if (scenarios) {
  env.OMNIGET_BENCH_SCENARIOS = scenarios;
}

function runCargo(args) {
  const res = spawnSync("nice", ["-n", "19", "cargo", ...args], {
    cwd: SRC_TAURI,
    env,
    encoding: "utf8",
    maxBuffer: 32 * 1024 * 1024,
  });
  if (res.status !== 0) {
    process.stderr.write(res.stdout || "");
    process.stderr.write(res.stderr || "");
    process.exit(res.status ?? 1);
  }
  return res.stdout || "";
}

function extractPrefixedJson(stdout, prefix) {
  for (const line of stdout.split(/\r?\n/)) {
    if (line.startsWith(prefix)) {
      return JSON.parse(line.slice(prefix.length));
    }
  }
  throw new Error(`Missing ${prefix} marker in benchmark output`);
}

console.log("Running OmniGet Download Engine Lab Benchmark (Local Loopback Lab — engine timing only)...");
const labOut = runCargo([
  "test",
  "--release",
  "-p",
  "omniget-core",
  "--test",
  "engine_lab_bench",
  "run_7_scenario_engine_lab",
  "--",
  "--ignored",
  "--nocapture",
]);
const lab = extractPrefixedJson(labOut, "BENCH_JSON:");

let responsiveness = null;
if (!skipResp) {
  console.log("Running OmniGet Responsiveness Benchmark...");
  const respOut = runCargo([
    "test",
    "--release",
    "--lib",
    "perf_bench::responsiveness_benchmark",
    "--",
    "--ignored",
    "--nocapture",
  ]);
  responsiveness = extractPrefixedJson(respOut, "RESPONSIVENESS_JSON:");
}

console.log("\n## Local Loopback Lab — engine timing only\n");
console.log(
  "| Scenario | Size | Median E2E (ms) | IQR (ms) | p95 (ms) | Throughput (MiB/s) | Startup (ms) | Conns | Reqs | Bytes Ratio | Refusals | Drops | Verified |",
);
console.log("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|");
for (const s of lab.scenarios) {
  const mb = s.size_bytes >= 1024 * 1024
    ? `${(s.size_bytes / (1024 * 1024)).toFixed(0)} MiB`
    : `${(s.size_bytes / 1024).toFixed(0)} KiB`;
  console.log(
    `| ${s.name} | ${mb} | ${s.median_e2e_ms} | ${s.iqr_e2e_ms} | ${s.p95_e2e_ms} | ${s.median_throughput_mibs} | ${s.median_startup_ms} | ${s.median_connections_opened} | ${s.median_requests_sent} | ${s.median_bytes_sent_ratio}x | ${s.median_refusals} | ${s.median_drops} | ${s.verified ? "OK" : "FAIL"} |`,
  );
}

if (responsiveness) {
  console.log("\n## App Responsiveness Benchmarks (Local Loopback Lab — engine timing only)\n");
  console.log(`- Enqueue → first emit: median ${responsiveness.enqueue_to_first_emit_median_ms} ms, p95 ${responsiveness.enqueue_to_first_emit_p95_ms} ms`);
  console.log(`- Pause/resume + live control roundtrip: median ${responsiveness.pause_resume_roundtrip_median_ms} ms, p95 ${responsiveness.pause_resume_roundtrip_p95_ms} ms`);
  console.log(`- 10,000-item queue snapshot + redaction: ${responsiveness.queue_10k_snapshot_ms} ms`);
  console.log(`- Idle scheduler wakeups (500ms window): ${responsiveness.scheduler_idle_wakeups}`);
  console.log(`- Bridge /v1/health p95: ${responsiveness.bridge_health_p95_ms} ms`);
  console.log(`- Bridge /v1/queue p95: ${responsiveness.bridge_queue_p95_ms} ms`);
}

if (outPath) {
  const payload = {
    generated_at: new Date().toISOString(),
    scope: "Local Loopback Lab — engine timing only",
    engine_lab: lab,
    responsiveness,
  };
  writeFileSync(resolve(outPath), JSON.stringify(payload, null, 2) + "\n", "utf8");
  console.log(`\nWrote benchmark report to ${resolve(outPath)}`);
}
