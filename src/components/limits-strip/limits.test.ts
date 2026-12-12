import { describe, expect, it } from "vitest";
import { moveStrip } from "./limits";

describe("limits strip keyboard positioning", () => {
  it("moves along the current edge without changing the other edge offsets", () => {
    const prefs = { edge: "top" as const, along: { left: 0.8 } };
    expect(moveStrip(prefs, "ArrowRight", false)).toEqual({ edge: "top", along: { top: 0.55, left: 0.8 } });
    expect(moveStrip(prefs, "ArrowLeft", true)).toEqual({ edge: "left", along: { left: 0.8 } });
    expect(moveStrip({ ...prefs, edge: "left" }, "ArrowUp", false)?.along.left).toBe(0.75);
  });

  it("stays on screen and leaves unrelated keys alone", () => {
    const prefs = { edge: "bottom" as const, along: { bottom: 0.99 } };
    expect(moveStrip(prefs, "ArrowRight", false)?.along.bottom).toBe(1);
    expect(moveStrip(prefs, "Home", false)?.along.bottom).toBe(0);
    expect(moveStrip(prefs, "Tab", false)).toBeNull();
  });
});
