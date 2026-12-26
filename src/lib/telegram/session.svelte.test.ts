import { afterEach, beforeEach, expect, it, vi } from "vitest";

const rune = ((value: unknown) => value) as never;
vi.stubGlobal("$state", Object.assign(rune, { raw: rune, snapshot: rune }));
vi.stubGlobal("$derived", Object.assign(rune, { by: (f: () => unknown) => f() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

it("a wait asked by Telegram counts down to zero and then leaves no timer", async () => {
  const { floodWait, startFloodWait } = await import("./session.svelte");
  startFloodWait(3);
  expect(floodWait.left).toBe(3);
  vi.advanceTimersByTime(1000);
  expect(floodWait.left).toBe(2);
  startFloodWait(1);
  expect(floodWait.left).toBe(2);
  vi.advanceTimersByTime(2000);
  expect(floodWait.left).toBe(0);
  expect(vi.getTimerCount()).toBe(0);
});
