import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

type DownloadStore = typeof import("./download-store.svelte");
let store: DownloadStore;

beforeEach(async () => {
  vi.resetModules();
  vi.stubGlobal("$state", <T>(value: T) => value);
  vi.stubGlobal("$derived", <T>(value: T) => value);
  store = await import("./download-store.svelte");
});

afterEach(() => {
  vi.unstubAllGlobals();
});

function item(id: number, statusType: string, error?: string) {
  return {
    id,
    url: `https://example.com/v/${id}`,
    platform: "youtube",
    title: `Video ${id}`,
    status: error ? { type: statusType, data: { message: error } } : { type: statusType },
    percent: statusType === "Complete" ? 100 : 12,
    speed_bytes_per_sec: 0,
    downloaded_bytes: 100,
    total_bytes: 1000,
    file_path: statusType === "Complete" ? `/tmp/${id}.mp4` : null,
    file_size_bytes: statusType === "Complete" ? 1000 : null,
    file_count: 1,
    thumbnail_url: null,
  };
}

describe("download-store", () => {
  it("keeps the MCP error for diagnostics but never offers the local retry command", () => {
    const code = "WORKER_DEPENDENCY_FILES_UNAVAILABLE";
    store.syncQueueState([{ ...item(1, "Error", code), platform: "mcp_worker" }, item(2, "Error", "HTTP 403")]);
    const rows = [...store.getDownloads().values()];
    expect(rows[0].error).toBe(code);
    expect(store.canRetryLocally(rows[0].platform)).toBe(false);
    expect(store.canRetryLocally(rows[1].platform)).toBe(true);
  });

  it("keeps queued rows in the order reported after a keyboard move or drag", () => {
    store.syncQueueState([item(1, "Queued"), item(2, "Active"), item(3, "Queued")]);
    store.syncQueueState([item(3, "Queued"), item(2, "Active"), item(1, "Queued")]);
    const rows = [...store.getDownloads().values()];
    expect(rows.filter((row) => row.status === "queued").map((row) => row.id)).toEqual([3, 1]);
    expect(store.getCounts().active).toBe(1);
  });

  it("counts both completed and errored downloads in getFinishedCount", () => {
    store.syncQueueState([
      item(1, "Complete"),
      item(2, "Error", "HTTP 403"),
      item(3, "Active"),
      item(4, "Queued"),
    ]);

    expect(store.getFinishedCount()).toBe(2);
    expect(store.getCounts().finished).toBe(2);
  });

  it("resets aggregate failures and batch state when the entire queue is cleared", () => {
    store.syncQueueState([
      item(1, "Active"),
      item(2, "Active"),
    ]);
    store.syncQueueState([
      item(1, "Active"),
      item(2, "Error", "Network timeout"),
    ]);
    expect(store.getAggregate().failedCount).toBe(1);

    store.syncQueueState([]);
    const agg = store.getAggregate();
    expect(store.getDownloads().size).toBe(0);
    expect(agg.outcome).toBe("idle");
    expect(agg.failedCount).toBe(0);
    expect(store.getFinishedCount()).toBe(0);
  });
});
