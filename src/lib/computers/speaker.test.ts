import { describe, expect, it } from "vitest";
import { startAt } from "./speaker";

describe("speaker", () => {
  it("plays one piece right after the other", () => {
    expect(startAt(10, 10.05)).toBe(10.05);
  });

  it("leaves a small cushion when it runs dry", () => {
    expect(startAt(10, 0)).toBeCloseTo(10.06);
    expect(startAt(10, 9.9)).toBeCloseTo(10.06);
  });

  it("drops sound that would play too late", () => {
    expect(startAt(10, 10.5)).toBeNull();
  });
});
