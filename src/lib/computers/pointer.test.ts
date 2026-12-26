import { describe, expect, it } from "vitest";
import { closest, fitted, place, scroll, shaped } from "./pointer";

describe("pointer", () => {
  const box = { left: 100, top: 50, width: 200, height: 100 };

  it("turns a click into a part of the screen", () => {
    expect(place({ clientX: 200, clientY: 100 }, box)).toEqual({ x: 0.5, y: 0.5 });
  });

  it("never leaves the screen, even while dragging out of it", () => {
    expect(place({ clientX: 0, clientY: 900 }, box)).toEqual({ x: 0, y: 1 });
    expect(place({ clientX: 10, clientY: 10 }, { left: 0, top: 0, width: 0, height: 0 }).x).toBe(0);
  });

  it("scrolls by pixels whatever the unit the browser uses", () => {
    expect(scroll({ deltaX: 0, deltaY: 120, deltaMode: 0 })).toEqual({ dx: 0, dy: 120 });
    expect(Math.round(scroll({ deltaX: 0, deltaY: 3, deltaMode: 1 }).dy)).toBe(100);
  });

  it("shows only the pointers it knows, whatever the other computer says", () => {
    expect(shaped("ew-resize")).toBe("ew-resize");
    expect(shaped("url(https://example.com/a.png), auto")).toBe("default");
    expect(shaped("")).toBe("default");
  });

  it("keeps the shape of the screen when it fits the window", () => {
    expect(fitted({ width: 1920, height: 1080 }, { width: 960, height: 960 })).toEqual({ width: 960, height: 540 });
    expect(fitted({ width: 0, height: 0 }, { width: 960, height: 960 })).toEqual({ width: 0, height: 0 });
  });

  it("finds the resolution that looks most like the window", () => {
    const sizes = [
      { width: 2560, height: 1440 },
      { width: 1920, height: 1080 },
      { width: 1280, height: 800 },
      { width: 1080, height: 1920 },
    ];
    expect(closest(sizes, { width: 1900, height: 1000 })).toEqual({ width: 1920, height: 1080 });
    expect(closest(sizes, { width: 1200, height: 780 })).toEqual({ width: 1280, height: 800 });
    expect(closest(sizes, { width: 900, height: 1700 })).toEqual({ width: 1080, height: 1920 });
    expect(closest([], { width: 900, height: 1700 })).toBeNull();
    expect(closest(sizes, { width: 0, height: 0 })).toBeNull();
  });
});
