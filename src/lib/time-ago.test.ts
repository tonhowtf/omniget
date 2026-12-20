import { describe, expect, it } from "vitest";
import timeAgo from "./time-ago";

describe("timeAgo locale-aware formatting", () => {
  it("formats non-pt/en locales without falling back to Portuguese", () => {
    const fiveMinAgo = Date.now() - 5 * 60 * 1000;
    const ru = timeAgo(fiveMinAgo, "ru");
    const zh = timeAgo(fiveMinAgo, "zh");
    const fa = timeAgo(fiveMinAgo, "fa");
    const de = timeAgo(fiveMinAgo, "de");

    for (const out of [ru, zh, fa, de]) {
      expect(out.length).toBeGreaterThan(0);
      expect(out).not.toContain("há ");
    }
    expect(timeAgo(fiveMinAgo, "pt")).toContain("5");
    expect(timeAgo(fiveMinAgo, "en")).toContain("5");
  });

  it("returns empty string for null, invalid, or future dates", () => {
    expect(timeAgo(null, "en")).toBe("");
    expect(timeAgo("not-a-date", "en")).toBe("");
    expect(timeAgo(Date.now() + 60_000, "en")).toBe("");
  });
});
