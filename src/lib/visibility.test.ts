import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { syncDocumentHiddenClass, visibleInterval } from "./visibility";

function createFakeDocument(initialHidden: boolean) {
  let hidden = initialHidden;
  const listeners = new Set<() => void>();
  const classes = new Set<string>();
  const doc = {
    get hidden() {
      return hidden;
    },
    setHidden(next: boolean) {
      hidden = next;
      for (const listener of listeners) listener();
    },
    addEventListener(event: string, listener: () => void) {
      if (event === "visibilitychange") listeners.add(listener);
    },
    removeEventListener(event: string, listener: () => void) {
      if (event === "visibilitychange") listeners.delete(listener);
    },
    documentElement: {
      classList: {
        toggle(name: string, force?: boolean) {
          if (force) classes.add(name);
          else classes.delete(name);
        },
        remove(name: string) {
          classes.delete(name);
        },
        contains(name: string) {
          return classes.has(name);
        },
      },
    },
  };
  return doc;
}

describe("visibleInterval", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("pauses when document becomes hidden and resumes when visible", () => {
    const fakeDoc = createFakeDocument(false);
    vi.stubGlobal("document", fakeDoc);

    const fn = vi.fn();
    const stop = visibleInterval(fn, 1000);

    vi.advanceTimersByTime(2500);
    expect(fn).toHaveBeenCalledTimes(2);

    fakeDoc.setHidden(true);
    vi.advanceTimersByTime(5000);
    expect(fn).toHaveBeenCalledTimes(2);

    fakeDoc.setHidden(false);
    vi.advanceTimersByTime(1000);
    expect(fn).toHaveBeenCalledTimes(3);

    stop();
    vi.advanceTimersByTime(3000);
    expect(fn).toHaveBeenCalledTimes(3);
  });

  it("does not start while document is initially hidden and can fire on visible", () => {
    const fakeDoc = createFakeDocument(true);
    vi.stubGlobal("document", fakeDoc);

    const fn = vi.fn();
    const stop = visibleInterval(fn, 1000, { runOnVisible: true });

    vi.advanceTimersByTime(5000);
    expect(fn).toHaveBeenCalledTimes(0);

    fakeDoc.setHidden(false);
    expect(fn).toHaveBeenCalledTimes(1);

    vi.advanceTimersByTime(1000);
    expect(fn).toHaveBeenCalledTimes(2);

    stop();
  });

  it("toggles app-hidden class on documentElement", () => {
    const fakeDoc = createFakeDocument(false);
    vi.stubGlobal("document", fakeDoc);

    const stop = syncDocumentHiddenClass();
    expect(fakeDoc.documentElement.classList.contains("app-hidden")).toBe(false);

    fakeDoc.setHidden(true);
    expect(fakeDoc.documentElement.classList.contains("app-hidden")).toBe(true);

    fakeDoc.setHidden(false);
    expect(fakeDoc.documentElement.classList.contains("app-hidden")).toBe(false);

    fakeDoc.setHidden(true);
    stop();
    expect(fakeDoc.documentElement.classList.contains("app-hidden")).toBe(false);
  });
});
