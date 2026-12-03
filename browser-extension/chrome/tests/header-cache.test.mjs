import test from "node:test";
import assert from "node:assert/strict";
import {
  clearHeaderCache,
  mergeSetCookies,
  recordRequestHeaders,
  resolveHeadersForUrl,
} from "../src/header-cache.js";

test("recordRequestHeaders stores allowlisted headers and merges Set-Cookie", async () => {
  clearHeaderCache();
  const now = 1_000_000;
  recordRequestHeaders(
    "https://cdn.example.com/video/stream.mp4?token=1",
    [
      { name: "Referer", value: "https://example.com/watch" },
      { name: "Authorization", value: "Bearer secret" },
      { name: "Cookie", value: "a=1; b=2" },
      { name: "Host", value: "cdn.example.com" },
    ],
    [
      { name: "Set-Cookie", value: "b=updated; Path=/; HttpOnly" },
      { name: "Set-Cookie", value: "c=3; Secure" },
    ],
    now
  );

  const exact = await resolveHeadersForUrl("https://cdn.example.com/video/stream.mp4?token=1", null, now + 1000);
  assert.equal(exact.Referer, "https://example.com/watch");
  assert.equal(exact.Authorization, "Bearer secret");
  assert.equal(exact.Host, undefined);
  assert.equal(exact.Cookie, "a=1; b=updated; c=3");

  const sameOrigin = await resolveHeadersForUrl("https://cdn.example.com/other.mp4", null, now + 2000);
  assert.equal(sameOrigin.Referer, "https://example.com/watch");
  assert.equal(sameOrigin.Cookie, undefined);

  const expired = await resolveHeadersForUrl("https://cdn.example.com/video/stream.mp4?token=1", null, now + 180_000);
  assert.equal(expired, null);
});

test("headers recorded over HTTPS are not reused for HTTP or another port", async () => {
  clearHeaderCache();
  const now = 2_000_000;
  recordRequestHeaders(
    "https://example.com/private",
    [
      { name: "Cookie", value: "sid=secret" },
      { name: "Authorization", value: "Bearer secret" },
    ],
    null,
    now
  );
  const asked = [];
  const cookieFor = async (url) => {
    asked.push(url);
    return "plain=1";
  };

  assert.equal(await resolveHeadersForUrl("http://example.com/file.zip", cookieFor, now + 1), null);
  assert.equal(await resolveHeadersForUrl("https://example.com:8443/file.zip", cookieFor, now + 1), null);
  assert.deepEqual(asked, []);
});

test("a same-origin fallback takes its cookies from the destination URL", async () => {
  clearHeaderCache();
  const now = 3_000_000;
  recordRequestHeaders(
    "https://example.com/private",
    [
      { name: "cookie", value: "sid=secret; scoped=only-private" },
      { name: "Authorization", value: "Bearer secret" },
    ],
    null,
    now
  );

  const headers = await resolveHeadersForUrl(
    "https://example.com/file.zip",
    async (url) => (url === "https://example.com/file.zip" ? "sid=secret" : "wrong"),
    now + 1
  );
  assert.deepEqual(headers, { Authorization: "Bearer secret", Cookie: "sid=secret" });

  const failing = await resolveHeadersForUrl(
    "https://example.com/file.zip",
    () => {
      throw new Error("no cookie access");
    },
    now + 1
  );
  assert.deepEqual(failing, { Authorization: "Bearer secret" });
});

test("a fallback without a recorded cookie never asks for one", async () => {
  clearHeaderCache();
  const now = 4_000_000;
  recordRequestHeaders("https://cdn.example.com/a.mp4", [{ name: "Referer", value: "https://example.com/" }], null, now);
  let asked = false;

  const headers = await resolveHeadersForUrl(
    "https://cdn.example.com/b.mp4",
    async () => {
      asked = true;
      return "sid=secret";
    },
    now + 1
  );
  assert.deepEqual(headers, { Referer: "https://example.com/" });
  assert.equal(asked, false);
});

test("mergeSetCookies preserves existing cookies when no Set-Cookie present", () => {
  assert.equal(mergeSetCookies("x=1", []), "x=1");
  assert.equal(mergeSetCookies("", [{ name: "set-cookie", value: "sid=abc; Path=/" }]), "sid=abc");
});
