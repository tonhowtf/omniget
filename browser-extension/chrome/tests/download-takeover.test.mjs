import test from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_TAKEOVER_CONFIG,
  isBypassActive,
  markBypassActive,
  normalizeTakeoverConfig,
  shouldInterceptDownload,
} from "../src/download-takeover.js";

test("takeover is disabled by default", () => {
  const res = shouldInterceptDownload(
    { url: "https://files.example.com/archive.zip", fileSize: 10_000_000 },
    DEFAULT_TAKEOVER_CONFIG
  );
  assert.equal(res.intercept, false);
  assert.equal(res.reason, "disabled");
});

test("takeover intercepts matching large HTTP downloads and skips small/blocked/bypassed ones", () => {
  const cfg = normalizeTakeoverConfig({
    enabled: true,
    minSizeKb: 512,
    interceptUnknownSize: false,
    bypassModifier: "alt",
    skipDomains: ["internal.local"],
    skipExtensions: ["html", "pdf"],
  });

  const ok = shouldInterceptDownload(
    { url: "https://cdn.example.com/release.tar.gz", fileSize: 2 * 1024 * 1024 },
    cfg,
    { bypass: false }
  );
  assert.equal(ok.intercept, true);

  assert.equal(
    shouldInterceptDownload({ url: "https://cdn.example.com/small.zip", fileSize: 100 * 1024 }, cfg, { bypass: false }).reason,
    "below-min-size"
  );
  assert.equal(
    shouldInterceptDownload({ url: "https://cdn.example.com/doc.pdf", fileSize: 5 * 1024 * 1024 }, cfg, { bypass: false }).reason,
    "skip-extension"
  );
  assert.equal(
    shouldInterceptDownload({ url: "https://sub.internal.local/file.iso", fileSize: 5 * 1024 * 1024 }, cfg, { bypass: false }).reason,
    "skip-domain"
  );
  assert.equal(
    shouldInterceptDownload({ url: "http://127.0.0.1:8080/file.iso", fileSize: 5 * 1024 * 1024 }, cfg, { bypass: false }).reason,
    "loopback"
  );
  assert.equal(
    shouldInterceptDownload({ url: "blob:https://example.com/123", fileSize: 5 * 1024 * 1024 }, cfg, { bypass: false }).reason,
    "non-http"
  );
  assert.equal(
    shouldInterceptDownload({ url: "https://cdn.example.com/release.zip", fileSize: -1 }, cfg, { bypass: false }).reason,
    "unknown-size"
  );
  assert.equal(
    shouldInterceptDownload({ url: "https://cdn.example.com/release.zip", fileSize: 5 * 1024 * 1024 }, cfg, { bypass: true }).reason,
    "bypass-shortcut"
  );
});

test("markBypassActive expires after duration", () => {
  markBypassActive(2000, 10_000);
  assert.equal(isBypassActive(11_000), true);
  assert.equal(isBypassActive(13_000), false);
});
