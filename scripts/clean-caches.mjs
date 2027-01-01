#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, rmSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(fileURLToPath(new URL(".", import.meta.url)), "..");
const tauriTarget = join(root, "src-tauri", "target");
const sharedCacheRoot = join(homedir(), ".cache", "omniget");
const devArtifactsDir = join(root, "docs", "dev-experience", "session", "artifacts");
const argv = process.argv.slice(2);

const USAGE = `Usage: node scripts/clean-caches.mjs [options]

Inspect and prune stale Rust build caches for OmniGet (dry-run by default).
Never deletes external git worktrees or docs/ content.

Options:
  --apply            Actually delete selected caches (default: dry-run report only)
  --days <n>         Age threshold in days for stale deps/incremental pruning (default: 7)
  --incremental      Prune target/*/incremental directories
  --stale-deps       Prune deps/build artifacts older than --days
  --worktree-cache   Prune ~/.cache/omniget/target and ~/.cache/omniget/target-win
  --dev-artifacts    Prune old docs/dev-experience/session/artifacts/* (keeps newest 1)
  --docker           Prune Docker omniget-release-linux-* target volumes (opt-in only)
  --all              Enable --incremental --stale-deps --worktree-cache --dev-artifacts (excludes --docker)
  -h, --help         Show this help message`;

if (argv.includes("-h") || argv.includes("--help")) {
  console.log(USAGE);
  process.exit(0);
}

const apply = argv.includes("--apply");
const daysIdx = argv.indexOf("--days");
const days = daysIdx >= 0 ? Math.max(0, Number(argv[daysIdx + 1]) || 7) : 7;
const cutoffMs = Date.now() - days * 86_400_000;

const wantAll = argv.includes("--all");
const explicitAny =
  wantAll ||
  argv.includes("--incremental") ||
  argv.includes("--stale-deps") ||
  argv.includes("--worktree-cache") ||
  argv.includes("--dev-artifacts") ||
  argv.includes("--docker");

const opts = {
  incremental: wantAll || argv.includes("--incremental") || !explicitAny,
  staleDeps: wantAll || argv.includes("--stale-deps") || !explicitAny,
  worktreeCache: wantAll || argv.includes("--worktree-cache") || !explicitAny,
  devArtifacts: wantAll || argv.includes("--dev-artifacts") || !explicitAny,
  docker: argv.includes("--docker"),
};

function fmtBytes(bytes) {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(2)} GiB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MiB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${bytes} B`;
}

function sizeOf(p) {
  if (!existsSync(p)) return 0;
  try {
    const st = statSync(p);
    if (!st.isDirectory()) return st.size;
    let total = 0;
    for (const entry of readdirSync(p, { withFileTypes: true })) {
      const full = join(p, entry.name);
      if (entry.isSymbolicLink()) continue;
      total += entry.isDirectory() ? sizeOf(full) : statSync(full).size;
    }
    return total;
  } catch {
    return 0;
  }
}

function findProfileDirs(base) {
  if (!existsSync(base)) return [];
  const out = [];
  for (const name of readdirSync(base)) {
    const full = join(base, name);
    try {
      if (!statSync(full).isDirectory()) continue;
    } catch {
      continue;
    }
    if (existsSync(join(full, "deps")) || existsSync(join(full, "incremental"))) {
      out.push(full);
    } else if (name.includes("-")) {
      for (const sub of readdirSync(full)) {
        const subFull = join(full, sub);
        if (existsSync(join(subFull, "deps")) || existsSync(join(subFull, "incremental"))) {
          out.push(subFull);
        }
      }
    }
  }
  return out;
}

const candidates = [];

if (opts.incremental) {
  for (const profileDir of findProfileDirs(tauriTarget)) {
    const inc = join(profileDir, "incremental");
    if (existsSync(inc)) {
      candidates.push({ path: inc, reason: "incremental cache", bytes: sizeOf(inc) });
    }
  }
}

if (opts.staleDeps) {
  for (const profileDir of findProfileDirs(tauriTarget)) {
    for (const sub of ["deps", "build"]) {
      const dir = join(profileDir, sub);
      if (!existsSync(dir)) continue;
      for (const entry of readdirSync(dir)) {
        const full = join(dir, entry);
        try {
          const st = statSync(full);
          if (st.mtimeMs < cutoffMs) {
            candidates.push({
              path: full,
              reason: `stale ${sub} (>${days}d)`,
              bytes: st.isDirectory() ? sizeOf(full) : st.size,
            });
          }
        } catch {}
      }
    }
  }
}

if (opts.devArtifacts && existsSync(devArtifactsDir)) {
  const dirs = readdirSync(devArtifactsDir, { withFileTypes: true })
    .filter((d) => d.isDirectory())
    .map((d) => {
      const full = join(devArtifactsDir, d.name);
      return { full, mtime: statSync(full).mtimeMs };
    })
    .sort((a, b) => b.mtime - a.mtime);
  for (const stale of dirs.slice(1)) {
    candidates.push({ path: stale.full, reason: "old dev:app artifact", bytes: sizeOf(stale.full) });
  }
}

if (opts.worktreeCache) {
  for (const sub of ["target", "target-win"]) {
    const full = join(sharedCacheRoot, sub);
    if (existsSync(full)) {
      candidates.push({ path: full, reason: "shared worktree/cross target", bytes: sizeOf(full) });
    }
  }
}

let totalBytes = 0;
let removedCount = 0;
console.log(apply ? "[clean-caches] APPLY mode" : "[clean-caches] DRY-RUN (pass --apply to delete)");

const grouped = new Map();
for (const c of candidates) {
  totalBytes += c.bytes;
  const g = grouped.get(c.reason) ?? { count: 0, bytes: 0 };
  g.count++;
  g.bytes += c.bytes;
  grouped.set(c.reason, g);
  if (apply) {
    try {
      rmSync(c.path, { recursive: true, force: true });
      removedCount++;
    } catch (e) {
      console.error(`  failed: ${c.path}: ${e.message}`);
    }
  }
}

for (const [reason, info] of grouped) {
  console.log(`  ${reason.padEnd(30)} ${String(info.count).padStart(5)} item(s)  ${fmtBytes(info.bytes)}`);
}
if (candidates.length === 0) {
  console.log("  nothing matched the selected filters");
} else {
  console.log(
    `\nTotal ${apply ? "reclaimed" : "reclaimable"}: ${fmtBytes(totalBytes)}` +
      (apply ? ` (${removedCount}/${candidates.length} removed)` : ""),
  );
}

if (opts.docker) {
  const listed = spawnSync("docker", ["volume", "ls", "-q", "--filter", "name=omniget-release-linux-"], {
    encoding: "utf8",
  });
  if (listed.status === 0) {
    const vols = listed.stdout
      .split("\n")
      .map((s) => s.trim())
      .filter((v) => v.endsWith("-target"));
    if (vols.length === 0) {
      console.log("\n[docker] no omniget-release-linux-*-target volumes found");
    } else if (apply) {
      for (const v of vols) {
        const rm = spawnSync("docker", ["volume", "rm", v], { encoding: "utf8" });
        console.log(`[docker] rm ${v}: ${rm.status === 0 ? "ok" : rm.stderr.trim()}`);
      }
    } else {
      console.log(`\n[docker] would remove volumes (with --docker --apply): ${vols.join(", ")}`);
    }
  } else {
    console.log("\n[docker] docker CLI unavailable or daemon not running");
  }
}

const wt = spawnSync("git", ["worktree", "list", "--porcelain"], { cwd: root, encoding: "utf8" });
if (wt.status === 0) {
  const linked = wt.stdout.split("\n").filter((l) => l.startsWith("worktree ")).length - 1;
  if (linked > 0) {
    console.log(`\n[advisory] ${linked} linked git worktree(s) detected (not touched; run 'git worktree list' to review)`);
  }
}
