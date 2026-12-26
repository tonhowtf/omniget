#!/usr/bin/env node
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const text = (file) => readFileSync(new URL("../" + file, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const json = (file) => JSON.parse(text(file));
const { version } = json("package.json");
assert.match(version, /^\d+\.\d+\.\d+(?:-[\w.]+)?$/);
if (process.argv[2]) assert.equal(process.argv[2], "v" + version, "Tag and checkout version differ");

const lock = json("package-lock.json");
const server = json("server.json");
const versions = {
  "package-lock.json": lock.version,
  "package-lock.json root": lock.packages[""].version,
  "src-tauri/tauri.conf.json": json("src-tauri/tauri.conf.json").version,
  "MCPB manifest": json("src-tauri/omniget-cli/mcpb/manifest.json").version,
  "server.json": server.version,
  "changelog fallback": text("src/lib/stores/changelog-store.svelte.ts").match(/currentVersion = "([^"]+)"/)?.[1],
};

const cargo = text("src-tauri/Cargo.lock");
for (const [name, file] of [["omniget", "src-tauri/Cargo.toml"], ["omniget-cli", "src-tauri/omniget-cli/Cargo.toml"], ["omniget-link", "src-tauri/crates/omniget-link/Cargo.toml"], ["omniget-fullcontrol", "src-tauri/crates/omniget-fullcontrol/Cargo.toml"]]) {
  const pkg = text(file).split(/^\[package\]$/m)[1]?.split(/^\[/m)[0];
  versions[file] = pkg?.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
  versions[name + " in Cargo.lock"] = cargo.split('[[package]]\nname = "' + name + '"\n')[1]?.match(/^version = "([^"]+)"/)?.[1];
}
for (const [file, value] of Object.entries(versions)) assert.equal(value, version, file + " is out of sync");
const bundles = server.packages.filter((pkg) => pkg.registryType === "mcpb");
assert.equal(bundles.length, 1);
assert.equal(bundles[0].identifier, "https://github.com/tonhowtf/omniget/releases/download/v" + version + "/omniget-mcp.mcpb");
assert.ok(!Object.hasOwn(bundles[0], "fileSha256"), "Only the generated registry record may carry a package digest");
const newest = text("flatpak/wtf.tonho.omniget.metainfo.xml").match(/<release version="([^"]+)"[^>]*>([\s\S]*?)<\/release>/);
assert.equal(newest?.[1], version, "Missing current AppStream release");
assert.match(newest[2], /<p>\s*[^\s<]/, "Empty AppStream notes");
assert.equal(text("CHANGELOG.md").match(/^## (\d+\.\d+\.\d+(?:-[\w.]+)?)(?=\s|$)/m)?.[1], version, "Missing changelog entry");
if (process.argv[3] === "--notes") {
  const entities = { lt: "<", gt: ">", quot: '"', apos: "'", amp: "&" };
  const notes = [...newest[2].matchAll(/<p>([\s\S]*?)<\/p>/g)].map((m) => m[1].trim()).join("\n\n");
  console.log(notes.replace(/&(lt|gt|quot|apos|amp);/g, (_, key) => entities[key]));
} else {
  console.log("Desktop, CLI, updater, MCPB and release notes match v" + version);
}
