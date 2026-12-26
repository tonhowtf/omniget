import { describe, expect, it } from "vitest";
import { popoverAbove } from "./popover-place";

function box(style: string) {
  const value = (name: string) => Number(new RegExp(`${name}: (-?[\\d.]+)px`).exec(style)?.[1] ?? NaN);
  return { left: value("left"), bottom: value("bottom"), top: value("top"), height: value("max-height") };
}

describe("popoverAbove", () => {
  for (const width of [800, 1100]) {
    for (const rtl of [false, true]) {
      it(`fits a ${width} wide window${rtl ? " read from right to left" : ""}`, () => {
        const anchor = rtl
          ? { left: width - 224, right: width - 8, top: 640, bottom: 672 }
          : { left: 8, right: 224, top: 640, bottom: 672 };
        const b = box(popoverAbove(anchor, { width, height: 700 }, rtl));
        expect(b.left).toBeGreaterThanOrEqual(12);
        expect(b.left + 368).toBeLessThanOrEqual(width - 12);
        expect(700 - b.bottom - b.height).toBeGreaterThanOrEqual(12);
      });
    }
  }

  it("opens downwards when the bell is near the top", () => {
    const b = box(popoverAbove({ left: 8, right: 48, top: 20, bottom: 50 }, { width: 800, height: 600 }, false));
    expect(b.top).toBe(58);
    expect(b.bottom).toBeNaN();
  });
});
