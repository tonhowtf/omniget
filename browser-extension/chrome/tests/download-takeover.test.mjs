import test from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_TAKEOVER_CONFIG,
  clearBypassUrls,
  clearLastDeclined,
  explainDeclinedReason,
  getLastDeclined,
  isBypassActive,
  isServiceWorkerOrEphemeralUrl,
  isSitePaused,
  isUrlBypassed,
  loadPausedSites,
  markBypassActive,
  markBypassUrl,
  normalizeTakeoverConfig,
  recordLastDeclined,
  setSitePaused,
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

test("service-worker and ephemeral URLs are never intercepted", () => {
  const cfg = normalizeTakeoverConfig({ enabled: true, minSizeKb: 0, interceptUnknownSize: true });
  const swUrls = [
    "https://web.telegram.org/k/d/12345",
    "https://web.telegram.org/a/progressive/document123",
    "https://8080-m-s-abc.us-west1-b.prod.r.colab.dev/files/output.zip",
    "https://colab.googleusercontent.com/files/a.zip?colab-runtime-proxy-token=xyz",
    "https://wetransfer.com/download/local-bartender/secret-key-1",
    "https://drive.google.com/viewerng/printpdf?id=abc",
    "https://docs.google.com/document/d/1/export?export=print",
  ];
  for (const url of swUrls) {
    assert.equal(isServiceWorkerOrEphemeralUrl(url), true, url);
    const res = shouldInterceptDownload({ url, fileSize: 20_000_000 }, cfg, { bypass: false });
    assert.equal(res.intercept, false, url);
    assert.equal(res.reason, "service-worker-url", url);
  }

  // Regular Drive direct downloads must still be eligible for takeover.
  const regularDrive = "https://drive.usercontent.google.com/download?id=123&confirm=t";
  assert.equal(isServiceWorkerOrEphemeralUrl(regularDrive), false);
  assert.equal(
    shouldInterceptDownload({ url: regularDrive, fileSize: 20_000_000 }, cfg, { bypass: false }).intercept,
    true
  );
});

test("URL-scoped bypass applies only to the bypassed link and its redirect hops", () => {
  clearBypassUrls();
  const cfg = normalizeTakeoverConfig({ enabled: true, minSizeKb: 0 });
  const linkA = "https://files.example.com/start#hash";
  const linkAFinal = "https://cdn.example.com/final.zip";
  const linkB = "https://files.example.com/other.zip";

  markBypassUrl(linkA, 8000, 100_000);
  assert.equal(isUrlBypassed("https://files.example.com/start", 104_000), true);

  const skippedDirect = shouldInterceptDownload(
    { url: "https://files.example.com/start", fileSize: 5_000_000 },
    cfg,
    { now: 104_000, bypass: false }
  );
  assert.equal(skippedDirect.reason, "bypass-shortcut");

  const skippedViaHop = shouldInterceptDownload(
    { url: linkAFinal, fileSize: 5_000_000 },
    cfg,
    { now: 104_000, bypass: false, redirectHops: ["https://files.example.com/start", linkAFinal] }
  );
  assert.equal(skippedViaHop.reason, "bypass-shortcut");

  const unrelated = shouldInterceptDownload(
    { url: linkB, fileSize: 5_000_000 },
    cfg,
    { now: 104_000, bypass: false }
  );
  assert.equal(unrelated.intercept, true);

  assert.equal(isUrlBypassed("https://files.example.com/start", 109_000), false);
  clearBypassUrls();
});

test("session-scoped pausedSites and lastDeclined tracking", async () => {
  const mem = {};
  const session = {
    async get(k) { return { [k]: mem[k] }; },
    async set(obj) { Object.assign(mem, obj); },
    async remove(k) { delete mem[k]; },
  };
  await loadPausedSites({ session });
  await setSitePaused("https://www.example.org/downloads", true, { session });
  const paused = await loadPausedSites({ session });
  assert.equal(isSitePaused("https://cdn.example.org/file.iso", paused), true);

  const cfg = normalizeTakeoverConfig({ enabled: true, minSizeKb: 1024 });
  const res = shouldInterceptDownload(
    { url: "https://cdn.other.net/archive.zip", referrer: "https://www.example.org/downloads", fileSize: 5_000_000 },
    cfg,
    { bypass: false, pausedSites: paused }
  );
  assert.equal(res.intercept, false);
  assert.equal(res.reason, "site-paused");

  // Non-actionable reasons are ignored; actionable ones are stored with human explanation.
  assert.equal(await recordLastDeclined({ name: "x", reason: "disabled" }, { session }), null);
  const rec = await recordLastDeclined(
    { name: "small.bin", reason: "below-min-size", why: explainDeclinedReason("below-min-size", cfg), url: "https://example.org/small.bin" },
    { session }
  );
  assert.equal(rec.why, "below 1 MB limit");
  const loaded = await getLastDeclined({ session });
  assert.equal(loaded.name, "small.bin");
  await clearLastDeclined({ session });
  assert.equal(await getLastDeclined({ session }), null);
});
