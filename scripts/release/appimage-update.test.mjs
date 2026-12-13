import assert from "node:assert/strict";
import { test } from "node:test";
import { appImageUpdateInfo, verifyAppImageUpdateInfo } from "./appimage-update.mjs";

const file = "/fixture/omniget_1.0.3_amd64.AppImage";
const expected = "gh-releases-zsync|tonhowtf|omniget|latest|*_amd64.AppImage.zsync";
const dump = (info) => `\nString dump of section '.upd_info':\n  [     0]  ${info}\n\n`;

test("the AppImage update pattern matches only the sidecar for its architecture", () => {
  assert.equal(appImageUpdateInfo("amd64"), expected);
  assert.equal(appImageUpdateInfo("aarch64"), expected.replace("amd64", "aarch64"));
  verifyAppImageUpdateInfo(file, expected, (tool, args, options) => {
    assert.equal(tool, "readelf");
    assert.deepEqual(args, ["--wide", "--string-dump=.upd_info", file]);
    assert.deepEqual(Object.keys(options.env).sort(), ["LC_ALL", "PATH"]);
    return dump(expected);
  });
});

test("missing, empty, shifted, duplicate and mismatched update information block collection", () => {
  for (const output of [
    "",
    "String dump of section '.upd_info':\n  No strings found in this section.\n",
    dump(expected).replace("[     0]", "[     1]"),
    dump(expected) + dump(expected),
    dump(expected.replace("amd64", "aarch64")),
    dump(expected.replace("tonhowtf", "other")),
    dump(expected + ".old"),
  ]) {
    assert.throws(() => verifyAppImageUpdateInfo(file, expected, () => output), /\.upd_info/);
  }
});
