#!/usr/bin/env node
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const [dir, flag, date, ...extra] = process.argv.slice(2);
const invalidFlag = flag !== undefined && (flag !== "--date" || !date);
if (!dir || dir.startsWith("--") || invalidFlag || extra.length) {
  console.error("usage: winget-manifest.mjs <dist-release/vX.Y.Z> [--date YYYY-MM-DD]");
  process.exit(1);
}
if (date && (!/^\d{4}-\d{2}-\d{2}$/.test(date) || new Date(date).toJSON()?.slice(0, 10) !== date)) {
  console.error("expected a valid publication date in YYYY-MM-DD format");
  process.exit(1);
}

const releaseDir = resolve(dir);
const release = JSON.parse(readFileSync(join(releaseDir, "latest.json"), "utf8"));
const version = release?.version;
if (typeof version !== "string" || version.length > 128 || !/^\d+\.\d+\.\d+$/.test(version)) {
  console.error("expected a stable X.Y.Z version in latest.json");
  process.exit(1);
}

const root = resolve(fileURLToPath(new URL("..", import.meta.url)));
const tauri = JSON.parse(readFileSync(join(root, "src-tauri", "tauri.conf.json"), "utf8"));
const productName = tauri.productName;
const arpPublisher = tauri.bundle?.publisher ?? tauri.identifier.split(".")[1];
const id = "tonhowtf.OmniGet";
const schema = "1.28.0";
const setup = `omniget_${version}_x64-setup.exe`;

const sums = readFileSync(join(releaseDir, "SHA256SUMS"), "utf8");
const matches = sums.split(/\r?\n/)
  .map((line) => line.trim().match(/^(\S+)\s+\*?(.+)$/))
  .filter((match) => match?.[2] === setup);
if (matches.length !== 1) {
  console.error(`expected exactly one entry for ${setup} in ${join(releaseDir, "SHA256SUMS")}`);
  process.exit(1);
}
const sha = matches[0][1].toUpperCase();
if (!/^[0-9A-F]{64}$/.test(sha)) {
  console.error(`invalid sha256 for ${setup}`);
  process.exit(1);
}

const TAGS = [
  "mcp",
  "mcp-server",
  "claude-code",
  "ai-agents",
  "download-manager",
  "video-downloader",
  "course-downloader",
  "media-downloader",
  "yt-dlp",
  "youtube-downloader",
  "tiktok-downloader",
  "instagram-downloader",
  "twitter-downloader",
  "bilibili-downloader",
  "tauri",
  "rust",
];
const MAX_NOTES = 10000;
function fitReleaseNotes(raw, maxLen) {
  const cleaned = raw
    .replace(/\r/g, "")
    .split("\n")
    .map((l) => l.replace(/^#+\s*/, "").replace(/\*\*/g, "").trimEnd())
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
  if (cleaned.length <= maxLen) return cleaned;
  const suffix = "\n...";
  // Drop a high surrogate left alone by the cut, so an emoji is never split.
  const head = cleaned.slice(0, maxLen - suffix.length).replace(/[\uD800-\uDBFF]$/, "");
  // A break in the first half would discard most of the notes, so try the next kind of boundary.
  const cut = ["\n", " "].map((c) => head.lastIndexOf(c)).find((i) => i >= head.length / 2) ?? head.length;
  return `${head.slice(0, cut).trimEnd()}${suffix}`;
}

const rawNotes = release.notes ?? "";
const plainNotes = fitReleaseNotes(rawNotes, MAX_NOTES);
const releaseNotes = plainNotes
  .split("\n")
  .map((l) => (l ? `  ${l}` : ""))
  .join("\n");

const header = (kind) =>
  `# yaml-language-server: $schema=https://aka.ms/winget-manifest.${kind}.${schema}.schema.json\n\n`;

const files = {
  [`${id}.yaml`]: `${header("version")}PackageIdentifier: ${id}
PackageVersion: ${version}
DefaultLocale: en-US
ManifestType: version
ManifestVersion: ${schema}
`,
  [`${id}.installer.yaml`]: `${header("installer")}PackageIdentifier: ${id}
PackageVersion: ${version}
InstallerLocale: en-US
InstallerType: nullsoft
Scope: user
InstallModes:
- interactive
- silent
- silentWithProgress
UpgradeBehavior: install
InstallerSwitches:
  Upgrade: /UPDATE
ProductCode: ${productName}
${date ? `ReleaseDate: ${date}\n` : ""}AppsAndFeaturesEntries:
- DisplayName: ${productName}
  Publisher: ${arpPublisher}
  DisplayVersion: ${version}
  ProductCode: ${productName}
InstallationMetadata:
  DefaultInstallLocation: '%LocalAppData%\\${productName}'
Installers:
- Architecture: x64
  InstallerUrl: https://github.com/tonhowtf/omniget/releases/download/v${version}/${setup}
  InstallerSha256: ${sha}
ManifestType: installer
ManifestVersion: ${schema}
`,
  [`${id}.locale.en-US.yaml`]: `${header("defaultLocale")}PackageIdentifier: ${id}
PackageVersion: ${version}
PackageLocale: en-US
Publisher: tonhowtf
PublisherUrl: https://github.com/tonhowtf
PublisherSupportUrl: https://github.com/tonhowtf/omniget/issues
Author: tonhowtf
PackageName: OmniGet
PackageUrl: https://getomniget.com
License: GPL-3.0
LicenseUrl: https://github.com/tonhowtf/omniget/blob/HEAD/LICENSE
ShortDescription: A local MCP server that gives your coding agent hands on your own computer, plus a media and course downloader.
Description: OmniGet runs on your computer and gives Claude Code, Codex, Cursor, VS Code and Gemini CLI tools to download and transcribe media, read pages, use your own logged-in accounts and drive the desktop. It is also a native downloader for videos, playlists, torrents and the online courses you bought, with a "Downloads only" mode.
Tags:
${TAGS.map((t) => `- ${t}`).join("\n")}
${releaseNotes ? `ReleaseNotes: |-\n${releaseNotes}\n` : ""}ReleaseNotesUrl: https://github.com/tonhowtf/omniget/releases/tag/v${version}
ManifestType: defaultLocale
ManifestVersion: ${schema}
`,
};

const out = join(releaseDir, "winget", "manifests", "t", "tonhowtf", "OmniGet", version);
mkdirSync(out, { recursive: true });
for (const [name, body] of Object.entries(files)) writeFileSync(join(out, name), body);
console.log(`winget manifests for ${version} in ${out}`);
console.log(`validate: winget validate --manifest "${out}"`);
console.log(`submit:   komac submit "${out}"  (or wingetcreate submit "${out}")`);
