import test from "node:test";
import assert from "node:assert/strict";
import { avToBv, normalizeBilibiliUrl, detectSiteAdapter, isDangerousCrawlHref } from "../src/site-adapters.js";
import { urlToRelPath } from "../src/site-clone.js";

test("avToBv converts known Bilibili av IDs to BV IDs", () => {
  assert.equal(avToBv(170001), "BV17x411w7KC");
  assert.equal(normalizeBilibiliUrl("https://www.bilibili.com/video/av170001?p=1"), "https://www.bilibili.com/video/BV17x411w7KC");
});

test("detectSiteAdapter recognizes all 8 supported platforms", () => {
  const cases = [
    ["https://www.youtube.com/watch?v=dQw4w9WgXcQ", "youtube"],
    ["https://x.com/user/status/12345", "x"],
    ["https://www.instagram.com/reel/AbCd123/", "instagram"],
    ["https://www.tiktok.com/@creator/video/999", "tiktok"],
    ["https://www.bilibili.com/video/BV17x411w7KC", "bilibili"],
    ["https://www.facebook.com/watch/?v=123", "facebook"],
    ["https://www.douyin.com/video/123", "douyin"],
    ["https://www.xiaohongshu.com/explore/abc", "xhs"],
  ];
  for (const [url, expected] of cases) {
    const adapter = detectSiteAdapter(url);
    assert.ok(adapter, `expected adapter for ${url}`);
    assert.equal(adapter.id, expected);
  }
  assert.equal(detectSiteAdapter("https://example.org/"), null);
});

test("isDangerousCrawlHref blocks logout and delete links", () => {
  assert.equal(isDangerousCrawlHref("/account/logout"), true);
  assert.equal(isDangerousCrawlHref("/settings?action=delete", "Delete"), true);
  assert.equal(isDangerousCrawlHref("/docs/getting-started", "Docs"), false);
});

test("urlToRelPath maps same-origin and cross-origin URLs safely", () => {
  assert.equal(urlToRelPath("https://example.com/", "https://example.com"), "index.html");
  assert.equal(urlToRelPath("https://example.com/docs", "https://example.com"), "docs.html");
  assert.equal(urlToRelPath("https://cdn.other.com/app.js", "https://example.com"), "_ext/cdn.other.com/app.js");
});
