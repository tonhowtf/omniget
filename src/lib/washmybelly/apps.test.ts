import { afterEach, describe, expect, it, vi } from "vitest";
import { inventoryRead } from "./apps";

describe("installed app inventory reads", () => {
  afterEach(() => { vi.useRealTimers(); });

  it("releases the loading state when an inventory source never returns", async () => {
    vi.useFakeTimers();
    const read = inventoryRead(new Promise<never>(() => {}), 100, "timed out");
    const failed = expect(read).rejects.toThrow("timed out");
    await vi.advanceTimersByTimeAsync(100);
    await failed;
    expect(vi.getTimerCount()).toBe(0);
  });

  it("preserves partial lists and native errors without leaving a timer behind", async () => {
    vi.useFakeTimers();
    const partial = { apps: [], total: 0, partial: true };
    await expect(inventoryRead(Promise.resolve(partial), 100, "timeout")).resolves.toBe(partial);
    await expect(inventoryRead(Promise.reject("registry"), 100, "timeout")).rejects.toBe("registry");
    expect(vi.getTimerCount()).toBe(0);
  });

  it("stops waiting for native replies when the user leaves", async () => {
    vi.useFakeTimers();
    const controller = new AbortController();
    const read = inventoryRead(new Promise<never>(() => {}), 100, "timeout", controller.signal);
    controller.abort();
    await expect(read).rejects.toThrow();
    expect(vi.getTimerCount()).toBe(0);
  });
});
