#!/usr/bin/env node
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const [dir, ...extra] = process.argv.slice(2);
if (!dir || dir.startsWith("--") || extra.length) {
  console.error("usage: package-manifests.mjs <dist-release/vX.Y.Z>");
  process.exit(1);
}

const releaseDir = resolve(dir);
const version = JSON.parse(readFileSync(join(releaseDir, "latest.json"), "utf8"))?.version;
if (typeof version !== "string" || !/^\d+\.\d+\.\d+$/.test(version)) {
  console.error("expected a stable X.Y.Z version in latest.json");
  process.exit(1);
}

const sums = readFileSync(join(releaseDir, "SHA256SUMS"), "utf8")
  .split(/\r?\n/)
  .map((line) => line.trim().match(/^(\S+)\s+\*?(.+)$/))
  .filter(Boolean);
function sha(file) {
  const found = sums.filter((m) => m[2] === file);
  if (found.length !== 1) {
    console.error(`expected exactly one entry for ${file} in SHA256SUMS`);
    process.exit(1);
  }
  const value = found[0][1].toLowerCase();
  if (!/^[0-9a-f]{64}$/.test(value)) {
    console.error(`invalid sha256 for ${file}`);
    process.exit(1);
  }
  return value;
}

const repo = "https://github.com/tonhowtf/omniget";
const portable = `omniget_${version}_x64-portable.zip`;
const zipSha = sha(portable);
const armSha = sha(`omniget_${version}_aarch64.dmg`);
const intelSha = sha(`omniget_${version}_x64.dmg`);
const identifier = "wtf.tonho.omniget";

const scoop = {
  version,
  description: "Local MCP server for coding agents, plus a media and course downloader",
  homepage: "https://getomniget.com",
  license: "GPL-3.0-only",
  architecture: {
    "64bit": { url: `${repo}/releases/download/v${version}/${portable}`, hash: zipSha },
  },
  pre_install: ['Set-Content -Path "$dir\\portable.txt" -Value "" -Encoding ASCII'],
  shortcuts: [["omniget.exe", "OmniGet"]],
  persist: "data",
  checkver: { github: repo },
  autoupdate: {
    architecture: {
      "64bit": { url: `${repo}/releases/download/v$version/omniget_$version_x64-portable.zip` },
    },
    hash: { url: `${repo}/releases/download/v$version/SHA256SUMS` },
  },
};

const cask = `cask "omniget" do
  arch arm: "aarch64", intel: "x64"

  version "${version}"
  sha256 arm:   "${armSha}",
         intel: "${intelSha}"

  url "${repo}/releases/download/v#{version}/omniget_#{version}_#{arch}.dmg"
  name "OmniGet"
  desc "Local MCP server for coding agents and media downloader"
  homepage "https://getomniget.com/"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on :macos

  app "omniget.app"

  zap trash: [
    "~/Library/Application Support/${identifier}",
    "~/Library/Caches/${identifier}",
    "~/Library/Preferences/${identifier}.plist",
    "~/Library/Saved Application State/${identifier}.savedState",
    "~/Library/WebKit/${identifier}",
  ]
end
`;

const out = join(releaseDir, "packages");
mkdirSync(join(out, "scoop"), { recursive: true });
mkdirSync(join(out, "homebrew"), { recursive: true });
writeFileSync(join(out, "scoop", "omniget.json"), `${JSON.stringify(scoop, null, 4)}\n`);
writeFileSync(join(out, "homebrew", "omniget.rb"), cask);
console.log(`scoop and homebrew manifests for ${version} in ${out}`);
console.log(`scoop:    scoop install "${join(out, "scoop", "omniget.json")}"`);
console.log(`homebrew: brew style --cask "${join(out, "homebrew", "omniget.rb")}"`);
