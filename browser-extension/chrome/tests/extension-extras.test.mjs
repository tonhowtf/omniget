import test from "node:test";
import assert from "node:assert/strict";
import { buildZip, crc32 } from "../src/zip-builder.js";
import {
  normalizeHost,
  hasRecognizedLoginCookie,
  isSiteSignInEnabled,
  setSiteSignInEnabled,
} from "../src/site-signin-prefs.js";

test("crc32 and buildZip produce valid PKZIP archive header and entries", () => {
  assert.equal(crc32(new TextEncoder().encode("123456789")), 0xcbf43926 >>> 0);
  const payload = new TextEncoder().encode("hello omniget");
  const zip = buildZip([{ name: "note.txt", data: payload }]);
  assert.equal(zip[0], 0x50);
  assert.equal(zip[1], 0x4b);
  assert.equal(zip[2], 0x03);
  assert.equal(zip[3], 0x04);
  assert.ok(zip.length > payload.length + 60);
});

test("hasRecognizedLoginCookie detects signed-in sessions for known sites", () => {
  assert.equal(normalizeHost("https://www.bilibili.com/video/BV1xx"), "bilibili.com");
  assert.equal(
    hasRecognizedLoginCookie("https://www.bilibili.com/video/BV1xx", [
      { name: "SESSDATA", value: "abc123" },
    ]),
    true
  );
  assert.equal(
    hasRecognizedLoginCookie("https://x.com/home", [{ name: "guest_id", value: "1" }]),
    false
  );
  assert.equal(
    hasRecognizedLoginCookie("https://x.com/home", [{ name: "auth_token", value: "tok" }]),
    true
  );
  assert.equal(
    hasRecognizedLoginCookie("https://www.udemy.com/course/rust/", [{ name: "access_token", value: "jwt" }]),
    true
  );
  assert.equal(
    hasRecognizedLoginCookie("https://acme.udemy.com/course/rust/", [{ name: "dj_session_id", value: "sess" }]),
    true
  );
  assert.equal(
    hasRecognizedLoginCookie("https://courseflix.net/course/1", [{ name: "token", value: "abc" }]),
    true
  );
  assert.equal(
    hasRecognizedLoginCookie("https://www.coursera.org/learn/ml", [{ name: "CAUTH", value: "xyz" }]),
    true
  );
});

test("site sign-in preference defaults to true and persists per host", async () => {
  const store = {};
  const mockStorage = {
    get: (keys, cb) => cb({ ...store }),
    set: (obj, cb) => {
      Object.assign(store, obj);
      cb();
    },
  };
  assert.equal(await isSiteSignInEnabled("https://www.youtube.com/watch?v=1", { storage: mockStorage }), true);
  await setSiteSignInEnabled("https://www.youtube.com/watch?v=1", false, { storage: mockStorage });
  assert.equal(await isSiteSignInEnabled("https://www.youtube.com/watch?v=2", { storage: mockStorage }), false);
  assert.equal(await isSiteSignInEnabled("https://x.com/home", { storage: mockStorage }), true);
});
