import test from "node:test";
import assert from "node:assert/strict";

import {
  chooseInitialPopupTab,
  filterQueueItems,
  formatDeclinedBanner,
  formatEta,
  formatQueueItemMeta,
  formatSpeed,
  normalizeQueueItem,
  summarizeQueueCounts,
} from "../src/popup-helpers.js";

test("normalizeQueueItem maps Rust QueueItemInfo fields (speed_bytes_per_sec, total_bytes, file_size_bytes)", () => {
  const active = normalizeQueueItem({
    id: 7,
    title: "Ubuntu ISO",
    url: "https://releases.ubuntu.com/ubuntu.iso",
    platform: "direct_file",
    status: { type: "Active" },
    percent: 42.6,
    speed_bytes_per_sec: 5 * 1024 * 1024,
    downloaded_bytes: 500 * 1024 * 1024,
    total_bytes: 1000 * 1024 * 1024,
    eta_seconds: 100,
    segments: [{}, {}, {}, {}],
  });

  assert.equal(active.statusType, "Active");
  assert.equal(active.category, "active");
  assert.equal(active.speedBytesPerSec, 5 * 1024 * 1024);
  assert.equal(active.totalBytes, 1000 * 1024 * 1024);
  assert.equal(active.segmentCount, 4);
  const meta = formatQueueItemMeta(active);
  assert.ok(meta.includes("5.0 MB/s"), meta);
  assert.ok(meta.includes("500.0 MB / 1000.0 MB"), meta);
  assert.ok(meta.includes("1m 40s"), meta);
  assert.ok(meta.includes("43%"), meta);
  assert.ok(meta.includes("4 conn"), meta);

  const completed = normalizeQueueItem({
    id: 8,
    title: "Lecture 1.mp4",
    platform: "udemy",
    status: { type: "Complete" },
    file_size_bytes: 128 * 1024 * 1024,
    file_path: "/Users/test/Downloads/Lecture 1.mp4",
  });
  assert.equal(completed.statusType, "Complete");
  assert.equal(completed.category, "done");
  assert.equal(completed.percent, 100);
  assert.equal(completed.totalBytes, 128 * 1024 * 1024);
  assert.ok(formatQueueItemMeta(completed).includes("128.0 MB"));
});

test("filterQueueItems and summarizeQueueCounts compute exact counts and search filtering", () => {
  const items = [
    { id: 1, title: "Rust Course.mp4", status: { type: "Active" }, speed_bytes_per_sec: 1024 },
    { id: 2, title: "Ubuntu.iso", status: { type: "Paused" } },
    { id: 3, title: "Clip.mp4", status: { type: "Complete" }, file_size_bytes: 2048 },
    { id: 4, title: "Broken.zip", status: { type: "Error", message: "403 Forbidden" } },
  ];

  const counts = summarizeQueueCounts(items);
  assert.deepEqual(counts, { all: 4, active: 2, running: 1, done: 1, failed: 1 });

  assert.equal(filterQueueItems(items, { filter: "active" }).length, 2);
  assert.equal(filterQueueItems(items, { filter: "done" }).length, 1);
  assert.equal(filterQueueItems(items, { filter: "failed" }).length, 1);
  assert.equal(filterQueueItems(items, { filter: "all", query: "rust" }).length, 1);
  assert.equal(filterQueueItems(items, { filter: "done", query: "rust" }).length, 0);
});

test("chooseInitialPopupTab prioritizes Page when media/course exists, else Downloads when active", () => {
  assert.equal(chooseInitialPopupTab({ hasCourse: true, activeDownloadCount: 3 }), "page");
  assert.equal(chooseInitialPopupTab({ hasMedia: true, activeDownloadCount: 2 }), "page");
  assert.equal(chooseInitialPopupTab({ hasKnownPlatform: true, activeDownloadCount: 1 }), "page");
  assert.equal(chooseInitialPopupTab({ activeDownloadCount: 2 }), "downloads");
  assert.equal(chooseInitialPopupTab({ activeDownloadCount: 0 }), "page");
});

test("formatSpeed, formatEta, and formatDeclinedBanner handle edge cases cleanly", () => {
  assert.equal(formatSpeed(0), "");
  assert.equal(formatSpeed(1024 * 1024), "1.0 MB/s");
  assert.equal(formatEta(0), "");
  assert.equal(formatEta(45), "45s");
  assert.equal(formatEta(3665), "1h 1m");
  assert.equal(
    formatDeclinedBanner({ name: "file.bin", why: "below 1 MB limit" }),
    'Left "file.bin" to browser — below 1 MB limit'
  );
  assert.equal(formatDeclinedBanner(null), "");
});
