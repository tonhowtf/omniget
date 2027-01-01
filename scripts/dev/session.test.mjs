import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { refillEmpty } from "./artifacts.mjs";
import { executable, isBuildOutput, stopTree, wantsDylib } from "./platform.mjs";

test("build output is recognised with either path separator", () => {
  for (const file of ["target/debug/omniget.exe", "target\\debug\\omniget.exe", "binaries\\yt-dlp.exe", "target", "crates\\a\\target\\x"]) {
    assert.equal(isBuildOutput(file), true, file);
  }
  for (const file of ["src/lib.rs", "src\\lib.rs", "src\\retarget\\a.rs", "crates\\omniget-link\\src\\binaries.rs"]) {
    assert.equal(isBuildOutput(file), false, file);
  }
});

test("copied programs keep the extension Windows needs to run them", () => {
  assert.equal(executable("omniget", "win32"), "omniget.exe");
  assert.equal(executable("omniget", "darwin"), "omniget");
});

test("stopping a program also ends what it started", async () => {
  const dir = mkdtempSync(join(tmpdir(), "omniget-stop-"));
  try {
    const inner = "setInterval(() => {}, 1000)";
    const outer = `const c = require("node:child_process").spawn(process.execPath, ["-e", ${JSON.stringify(inner)}], { stdio: "ignore" }); console.log(c.pid); setInterval(() => {}, 1000)`;
    const child = spawn(process.execPath, ["-e", outer], { cwd: dir, detached: process.platform !== "win32", stdio: ["ignore", "pipe", "ignore"] });
    const grandchild = Number(await new Promise((done) => child.stdout.once("data", (data) => done(String(data)))));
    const ended = new Promise((done) => child.once("exit", done));
    stopTree(child, "SIGKILL");
    await ended;
    let running = true;
    for (let i = 0; running && i < 50; i++) {
      try { process.kill(grandchild, 0); } catch { running = false; }
      if (running) await new Promise((done) => setTimeout(done, 100));
    }
    assert.equal(running, false, "the inner program kept running");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("an empty worker is filled again from the file cargo linked", () => {
  const dir = mkdtempSync(join(tmpdir(), "omniget-refill-"));
  try {
    const worker = join(dir, "omniget-worker.exe");
    mkdirSync(join(dir, "deps"));
    writeFileSync(worker, "");
    writeFileSync(join(dir, "deps", "omniget_worker-0a1b.exe"), "linked");
    writeFileSync(join(dir, "deps", "omniget_worker_tests-0a1b.exe"), "other");
    refillEmpty(worker);
    assert.equal(readFileSync(worker, "utf8"), "linked");
    writeFileSync(worker, "mine");
    refillEmpty(worker);
    assert.equal(readFileSync(worker, "utf8"), "mine");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("the fast mode shares a library only where the linker accepts it", () => {
  assert.equal(wantsDylib({}, ["start", "--dylib"], "darwin"), true);
  assert.equal(wantsDylib({ OMNIGET_DEV_DYLIB: "1" }, ["start"], "linux"), true);
  assert.equal(wantsDylib({ OMNIGET_DEV_DYLIB: "1" }, ["start", "--dylib"], "win32"), false);
  assert.equal(wantsDylib({}, ["start"], "darwin"), false);
});
