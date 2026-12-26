import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

export function appImageUpdateInfo(arch) {
  return `gh-releases-zsync|tonhowtf|omniget|latest|*_${arch}.AppImage.zsync`;
}

export function verifyAppImageUpdateInfo(file, expected, run = execFileSync) {
  const dump = run("readelf", ["--wide", "--string-dump=.upd_info", file], {
    encoding: "utf8",
    env: { PATH: process.env.PATH, LC_ALL: "C" },
  });
  // readelf can exit successfully even for a missing or empty section.
  const entries = [...dump.matchAll(/^[ \t]*\[[ \t]*([0-9a-f]+)\][ \t]+(.*)$/gim)];
  if (entries.length !== 1 || !/^0+$/.test(entries[0][1]) || entries[0][2] !== expected) {
    throw new Error(`Invalid .upd_info in ${file}. Rebuild the AppImage with ${expected}`);
  }
}

export function useLocalGtkPlugin(plugin, targetDir) {
  const tools = join(targetDir, ".tauri");
  mkdirSync(tools, { recursive: true });
  const local = join(tools, basename(plugin));
  copyFileSync(plugin, local);
  chmodSync(local, 0o755);
  return { bundle: { useLocalToolsDir: true } };
}

export function verifyAppImageBackend(file, run = execFileSync) {
  const dir = mkdtempSync(join(tmpdir(), "omniget-appimage-"));
  try {
    for (const pattern of ["AppRun*", "apprun-hooks/*"]) {
      run(file, ["--appimage-extract", pattern], { cwd: dir, stdio: "ignore" });
    }
    const scripts = readdirSync(dir, { recursive: true, withFileTypes: true }).filter((e) => e.isFile());
    if (!scripts.some((e) => e.name.endsWith("gtk.sh"))) {
      throw new Error(`Could not find the GTK start script in ${file}`);
    }
    for (const entry of scripts) {
      const text = readFileSync(join(entry.parentPath, entry.name), "latin1");
      if (/GDK_BACKEND=["']?x11/.test(text)) {
        throw new Error(`${file} forces GDK_BACKEND=x11 in ${entry.name}, so it does not open on Wayland without XWayland`);
      }
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
