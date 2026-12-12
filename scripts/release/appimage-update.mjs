import { execFileSync } from "node:child_process";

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
