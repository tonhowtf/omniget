import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("./debug-store.svelte", () => ({ addLog: vi.fn() }));

type ToastStore = typeof import("./toast-store.svelte");
let store: ToastStore;

beforeEach(async () => {
  vi.useFakeTimers();
  vi.resetModules();
  vi.stubGlobal("$state", <T>(value: T) => value);
  vi.stubGlobal("$derived", <T>(value: T) => value);
  store = await import("./toast-store.svelte");
  store.resetToastsForTest();
});

afterEach(() => {
  store.resetToastsForTest();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("toast-store", () => {
  it("announces notifications only in the top dialog and returns them to the page on close", () => {
    const drawer = Symbol();
    const video = Symbol();
    const closeDrawer = store.registerModalToastHost(drawer);
    const id = store.showToast("success", "Saved");
    expect(store.getToasts()).toEqual([]);
    expect(store.getToasts(drawer).map((item) => item.id)).toEqual([id]);
    const closeVideo = store.registerModalToastHost(video);
    store.showToast("error", "Failed");
    expect(store.getToasts(drawer)).toEqual([]);
    expect(store.getToasts(video).map((item) => item.message)).toEqual(["Saved", "Failed"]);
    closeVideo();
    expect(store.getToasts(drawer)).toHaveLength(2);
    closeDrawer();
    expect(store.getToasts()).toHaveLength(2);
    expect(store.getNotificationHistory()).toHaveLength(2);
  });

  it("resumes a focused toast when its dialog closes", () => {
    const close = store.registerModalToastHost(Symbol());
    const id = store.showToast("error", "Failed", 1000);
    store.pauseToast(id);
    close();
    vi.advanceTimersByTime(1300);
    expect(store.getToasts()).toEqual([]);
  });

  it("supports legacy numeric duration and rich options with title and actions", () => {
    const onClick = vi.fn();
    store.showToast("info", "Plain message", 3000);
    store.showToast("success", "Lesson 01.mp4", {
      title: "Download complete",
      thumbnail: "https://example.com/thumb.jpg",
      actions: [{ label: "Open", primary: true, onClick }],
    });

    const visible = store.getToasts();
    expect(visible).toHaveLength(2);
    expect(visible[0].message).toBe("Plain message");
    expect(visible[0].durationMs).toBe(3000);
    expect(visible[1].title).toBe("Download complete");
    expect(visible[1].thumbnail).toBe("https://example.com/thumb.jpg");
    expect(visible[1].actions).toHaveLength(1);
    expect(store.getUnreadNotificationCount()).toBe(2);
    expect(store.getNotificationHistory()).toHaveLength(2);
  });

  it("pauses and resumes auto-dismiss cleanly on hover", () => {
    const id = store.showToast("warning", "Hold on", 2000);
    vi.advanceTimersByTime(1000);
    store.pauseToast(id);

    vi.advanceTimersByTime(5000);
    expect(store.getToasts().find((t) => t.id === id)?.closing).toBe(false);

    store.resumeToast(id);
    vi.advanceTimersByTime(999);
    expect(store.getToasts().find((t) => t.id === id)?.closing).toBe(false);

    vi.advanceTimersByTime(50);
    expect(store.getToasts().find((t) => t.id === id)?.closing).toBe(true);

    vi.advanceTimersByTime(250);
    expect(store.getToasts().find((t) => t.id === id)).toBeUndefined();
  });

  it("tracks unread counts and clears history", () => {
    store.showToast("error", "Failed");
    expect(store.getUnreadNotificationCount()).toBe(1);
    store.markAllNotificationsRead();
    expect(store.getUnreadNotificationCount()).toBe(0);
    store.clearNotificationHistory();
    expect(store.getNotificationHistory()).toHaveLength(0);
  });

  it("pauses floating toasts while notification center is open and resumes on close", () => {
    const id = store.showToast("success", "Saved", 2000);
    expect(store.isNotificationCenterOpen()).toBe(false);

    store.setNotificationCenterOpen(true);
    expect(store.isNotificationCenterOpen()).toBe(true);
    expect(store.getUnreadNotificationCount()).toBe(0);
    expect(store.getToasts().find((t) => t.id === id)?.paused).toBe(true);

    vi.advanceTimersByTime(5000);
    expect(store.getToasts().find((t) => t.id === id)?.closing).toBe(false);

    store.setNotificationCenterOpen(false);
    expect(store.getToasts().find((t) => t.id === id)?.paused).toBe(false);
  });
});
