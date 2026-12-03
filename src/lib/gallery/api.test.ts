import { describe, expect, it } from "vitest";
import { formatDuration, formatFileSize } from "./api";

describe("gallery formatting helpers", () => {
  it("formats durations cleanly", () => {
    expect(formatDuration(null)).toBe("");
    expect(formatDuration(0)).toBe("");
    expect(formatDuration(65)).toBe("1:05");
    expect(formatDuration(3661)).toBe("1:01:01");
  });

  it("formats byte sizes cleanly", () => {
    expect(formatFileSize(0)).toBe("");
    expect(formatFileSize(512)).toBe("512 B");
    expect(formatFileSize(1536)).toBe("1.5 KB");
    expect(formatFileSize(15 * 1024 * 1024)).toBe("15 MB");
  });
});
