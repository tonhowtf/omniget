import test from "node:test";
import assert from "node:assert/strict";
import {
  clearHeaderCache,
  lookupHeadersForUrl,
  mergeSetCookies,
  recordRequestHeaders,
} from "../src/header-cache.js";

test("recordRequestHeaders stores allowlisted headers and merges Set-Cookie", () => {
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

  const exact = lookupHeadersForUrl("https://cdn.example.com/video/stream.mp4?token=1", now + 1000);
  assert.equal(exact.Referer, "https://example.com/watch");
  assert.equal(exact.Authorization, "Bearer secret");
  assert.equal(exact.Host, undefined);
  assert.equal(exact.Cookie, "a=1; b=updated; c=3");

  const hostFallback = lookupHeadersForUrl("https://cdn.example.com/other.mp4", now + 2000);
  assert.equal(hostFallback.Referer, "https://example.com/watch");

  const expired = lookupHeadersForUrl("https://cdn.example.com/video/stream.mp4?token=1", now + 180_000);
  assert.equal(expired, null);
});

test("mergeSetCookies preserves existing cookies when no Set-Cookie present", () => {
  assert.equal(mergeSetCookies("x=1", []), "x=1");
  assert.equal(mergeSetCookies("", [{ name: "set-cookie", value: "sid=abc; Path=/" }]), "sid=abc");
});
