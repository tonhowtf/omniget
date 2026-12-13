import test from "node:test";
import assert from "node:assert/strict";

import {
  MAX_PENDING_REQUESTS,
  getResponseTotalSize,
  inferSubtitleMeta,
  isSubtitleResource,
  mergeStoredMedia,
  parseContentRangeTotal,
  responseSupportsRange,
  trimPendingRequests,
} from "../src/media-sniffer.js";

function pendingOfSize(size) {
  const map = new Map();
  for (let i = 0; i < size; i++) map.set(`req-${i}`, { tabId: 1 });
  return map;
}

test("trimPendingRequests leaves a map under the cap untouched", () => {
  const pending = pendingOfSize(10);
  assert.equal(trimPendingRequests(pending, 16), 0);
  assert.equal(pending.size, 10);
});

test("trimPendingRequests drops the oldest half once the cap is exceeded", () => {
  const pending = pendingOfSize(17);
  assert.equal(trimPendingRequests(pending, 16), 8);
  assert.equal(pending.size, 9);
  assert.equal(pending.has("req-0"), false);
  assert.equal(pending.has("req-7"), false);
  assert.equal(pending.has("req-8"), true);
  assert.equal(pending.has("req-16"), true);
});

test("trimPendingRequests keeps a leaking map bounded across many rounds", () => {
  const pending = new Map();
  for (let i = 0; i < 20_000; i++) {
    pending.set(`req-${i}`, { tabId: 1 });
    trimPendingRequests(pending, 64);
    assert.ok(pending.size <= 64);
  }
  assert.ok(pending.has("req-19999"));
});

test("MAX_PENDING_REQUESTS is the documented default", () => {
  assert.equal(MAX_PENDING_REQUESTS, 4096);
  const pending = pendingOfSize(MAX_PENDING_REQUESTS + 1);
  assert.equal(trimPendingRequests(pending), 2048);
});

test("mergeStoredMedia fills an empty page from storage", () => {
  const target = new Map();
  const added = mergeStoredMedia(target, "https://example.com/watch", [
    ["https://cdn.example.com/a.m3u8", { url: "https://cdn.example.com/a.m3u8" }],
    ["https://cdn.example.com/b.mp4", { url: "https://cdn.example.com/b.mp4" }],
  ]);

  assert.equal(added, 2);
  assert.equal(target.get("https://example.com/watch").size, 2);
});

test("mergeStoredMedia never drops a detection that arrived first", () => {
  const live = { url: "https://cdn.example.com/a.m3u8", detectedAt: 2000, live: true };
  const stored = { url: "https://cdn.example.com/a.m3u8", detectedAt: 1000, live: false };
  const target = new Map([["https://example.com/watch", new Map([[live.url, live]])]]);

  const added = mergeStoredMedia(target, "https://example.com/watch", [
    [stored.url, stored],
    ["https://cdn.example.com/old.mp4", { url: "https://cdn.example.com/old.mp4" }],
  ]);

  const page = target.get("https://example.com/watch");
  assert.equal(added, 1);
  assert.equal(page.size, 2);
  assert.equal(page.get(live.url), live);
  assert.equal(page.get(live.url).live, true);
});

test("mergeStoredMedia leaves other pages untouched", () => {
  const other = new Map([["https://cdn.example.com/x.mp4", { url: "x" }]]);
  const target = new Map([["https://other.com/page", other]]);
  mergeStoredMedia(target, "https://example.com/watch", []);

  assert.equal(target.get("https://other.com/page"), other);
  assert.equal(target.size, 2);
});

test("parseContentRangeTotal and getResponseTotalSize extract full file size from 206 responses", () => {
  const headers = [
    { name: "Content-Length", value: "1048576" },
    { name: "Content-Range", value: "bytes 0-1048575/52428800" },
  ];
  assert.equal(parseContentRangeTotal(headers), 52428800);
  assert.equal(getResponseTotalSize(headers), 52428800);
  assert.equal(responseSupportsRange(headers), true);
  assert.equal(parseContentRangeTotal([{ name: "Content-Range", value: "bytes 0-100/*" }]), 0);
  assert.equal(
    getResponseTotalSize([{ name: "Content-Length", value: "2048" }]),
    2048
  );
  assert.equal(responseSupportsRange([{ name: "Accept-Ranges", value: "bytes" }]), true);
  assert.equal(responseSupportsRange([{ name: "Accept-Ranges", value: "none" }]), false);
});

test("isSubtitleResource and inferSubtitleMeta detect external subtitle tracks", () => {
  assert.equal(isSubtitleResource("https://cdn.udemy.com/captions/en.vtt", ""), true);
  assert.equal(isSubtitleResource("https://cdn.example.com/tracks/lecture.srt?sig=1", ""), true);
  assert.equal(isSubtitleResource("https://cdn.example.com/captions/sub.ttml", ""), true);
  assert.equal(isSubtitleResource("https://cdn.example.com/sub?id=42", "text/vtt; charset=utf-8"), true);
  assert.equal(isSubtitleResource("https://cdn.example.com/sub?id=42", "application/ttml+xml"), true);
  assert.equal(isSubtitleResource("https://cdn.example.com/video.mp4", "video/mp4"), false);
  assert.equal(isSubtitleResource("https://cdn.example.com/master.m3u8", "application/x-mpegurl"), false);

  const vttMeta = inferSubtitleMeta("https://cdn.example.com/subs/captions_pt-BR.vtt?lang=pt-BR", "text/vtt");
  assert.equal(vttMeta.format, "vtt");
  assert.equal(vttMeta.lang, "pt-BR");

  const srtMeta = inferSubtitleMeta("https://cdn.example.com/subs/lecture.en.srt", "application/x-subrip");
  assert.equal(srtMeta.format, "srt");
  assert.equal(srtMeta.lang, "en");
});
