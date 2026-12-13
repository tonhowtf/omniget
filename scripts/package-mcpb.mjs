#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync, constants, copyFileSync, createReadStream, lstatSync, mkdirSync, mkdtempSync,
  readdirSync, readFileSync, rmSync, utimesSync, writeFileSync,
} from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const bundle = "omniget-mcp.mcpb";
const darwin = "server/darwin/omniget-mcp";
const linux = "server/linux/omniget-mcp";
const win32 = "server/win32/omniget-mcp.exe";
const members = ["manifest.json", "icon.png", darwin, linux, win32];
const json = (file) => JSON.parse(readFileSync(file, "utf8"));

function check(ok, message) {
  if (!ok) throw new Error(message);
}

function tool(name, args, cwd) {
  return execFileSync("/usr/bin/" + name, args, {
    cwd, timeout: 60_000, maxBuffer: 64 * 1024 * 1024,
    env: { PATH: "/usr/bin:/bin", LC_ALL: "C", TZ: "UTC", COPYFILE_DISABLE: "1" },
  });
}

async function sha256(file) {
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return hash.digest("hex");
}

function checkMac(file, expected) {
  const archs = tool("lipo", ["-archs", file]).toString().trim().split(/\s+/).sort();
  check(archs.join(" ") === expected, "Expected macOS " + expected);
  tool("codesign", ["--verify", "--strict", "--all-architectures", file]);
}

export async function packageMcpb(input, output, project = root) {
  input = resolve(input);
  output = resolve(output);
  const { version } = json(join(project, "package.json"));
  const manifestPath = join(project, "src-tauri/omniget-cli/mcpb/manifest.json");
  const manifest = json(manifestPath);
  const server = json(join(project, "server.json"));
  const packages = server.packages.filter((entry) => entry.registryType === "mcpb");
  const config = manifest.server.mcp_config;
  check(/^\d+\.\d+\.\d+(?:-[\w.]+)?$/.test(version)
    && manifest.version === version && server.version === version, "MCPB version mismatch");
  check(packages.length === 1 && packages[0].transport.type === "stdio"
    && packages[0].identifier === "https://github.com/tonhowtf/omniget/releases/download/v" + version + "/" + bundle,
    "Invalid MCPB registry entry");
  const command = (file) => "${__dirname}/" + file;
  check(manifest.name === "omniget-mcp" && manifest.icon === "icon.png"
    && manifest.server.type === "binary" && manifest.server.entry_point === darwin
    && [...manifest.compatibility.platforms].sort().join() === "darwin,linux,win32"
    && config.command === command(darwin)
    && config.platform_overrides.linux.command === command(linux)
    && config.platform_overrides.win32.command === command(win32), "Unexpected MCPB layout");

  mkdirSync(output, { recursive: true });
  check(lstatSync(output).isDirectory() && !readdirSync(output).length, "Output directory must be empty");
  const work = mkdtempSync(join(output, ".mcpb-"));
  try {
    const sums = readFileSync(join(input, "SHA256SUMS"), "utf8").split(/\r?\n/)
      .map((line) => line.match(/^([\da-f]{64}) [ *](.+)$/)).filter(Boolean);
    const stage = join(work, "stage");
    for (const os of ["darwin", "linux", "win32"]) mkdirSync(join(stage, "server", os), { recursive: true });
    copyFileSync(manifestPath, join(stage, "manifest.json"));
    copyFileSync(join(project, "src-tauri/icons/icon.png"), join(stage, "icon.png"));

    async function adapter(target, dest) {
      const windows = target.endsWith("-msvc");
      const name = "omniget-cli-" + version + "-" + target + (windows ? ".zip" : ".tar.gz");
      const archive = join(input, name);
      const member = windows ? "omniget-mcp.exe" : "omniget-mcp";
      const entries = sums.filter(([, , file]) => file === name);
      check(entries.length === 1, "Missing or duplicate checksum for " + name);
      check(lstatSync(archive).isFile() && await sha256(archive) === entries[0][1], "Checksum mismatch for " + name);
      check(process.platform === "darwin", "MCPB assembly requires macOS");
      const names = tool("tar", ["-tf", archive]).toString().split("\n");
      check(names.filter((n) => n === member).length === 1, "Expected a single " + member + " in " + name);
      writeFileSync(dest, tool("tar", ["-xOf", archive, member]), { flag: "wx", mode: 0o755 });
    }

    const arm = join(work, "arm64");
    const intel = join(work, "x86_64");
    await adapter("aarch64-apple-darwin", arm);
    checkMac(arm, "arm64");
    await adapter("x86_64-apple-darwin", intel);
    checkMac(intel, "x86_64");
    await adapter("x86_64-unknown-linux-gnu", join(stage, linux));
    await adapter("x86_64-pc-windows-msvc", join(stage, win32));
    tool("lipo", ["-create", arm, intel, "-output", join(stage, darwin)]);
    checkMac(join(stage, darwin), "arm64 x86_64");
    check(/^ELF 64-bit LSB (pie )?executable, x86-64,/.test(tool("file", ["-b", join(stage, linux)])), "Expected Linux x86_64");
    check(/^PE32\+ executable .*x86-64,/.test(tool("file", ["-b", join(stage, win32)])), "Expected Windows x86_64");

    for (const file of members) {
      chmodSync(join(stage, file), file.startsWith("server/") ? 0o755 : 0o644);
      utimesSync(join(stage, file), 946684800, 946684800);
    }
    const packed = join(work, bundle);
    tool("zip", ["-X", "-q", packed, ...members], stage);
    tool("unzip", ["-tqq", packed]);
    const names = tool("tar", ["-tf", packed]).toString().trim().split("\n");
    check(names.join("\n") === members.join("\n"), "Unexpected MCPB entries");
    const unpacked = join(work, "unpacked");
    mkdirSync(unpacked);
    tool("tar", ["-xpf", packed], unpacked);
    for (const file of members) {
      const actual = join(unpacked, file);
      const stat = lstatSync(actual);
      check(stat.isFile() && (!file.startsWith("server/") || (stat.mode & 0o111) === 0o111)
        && await sha256(actual) === await sha256(join(stage, file)), "MCPB verification failed for " + file);
    }
    packages[0].fileSha256 = await sha256(packed);
    copyFileSync(packed, join(output, bundle), constants.COPYFILE_EXCL);
    writeFileSync(join(output, "server.json"), JSON.stringify(server, null, 2) + "\n", { flag: "wx" });
    return packages[0].fileSha256;
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    check(process.argv.length === 4, "Usage: node scripts/package-mcpb.mjs <cli-dir> <empty-out-dir>");
    console.log(await packageMcpb(process.argv[2], process.argv[3]), " " + bundle);
  } catch (error) {
    console.error("package-mcpb: " + error.message);
    process.exitCode = 1;
  }
}
