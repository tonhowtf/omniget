import { describe, expect, it } from "vitest";

import { platformDisplayName } from "./platform-display-names";

describe("platformDisplayName", () => {
  it("names the site of a download an agent asked for", () => {
    expect(platformDisplayName("mcp_worker", "https://www.youtube.com/watch?v=abc")).toBe("YouTube");
    expect(platformDisplayName("mcp_worker", "https://youtu.be/abc")).toBe("YouTube");
    expect(platformDisplayName("mcp_worker", "https://player.vimeo.com/video/1")).toBe("Vimeo");
    expect(platformDisplayName("mcp_worker", "https://x.com/a/status/1")).toBe("X (Twitter)");
    expect(platformDisplayName("mcp_worker", "https://v.qq.com/x/page/a.html")).toBe("v.qq.com");
  });

  it("falls back to a neutral name without a readable address", () => {
    expect(platformDisplayName("mcp_worker")).toBe("Web");
    expect(platformDisplayName("mcp_worker", "not an address")).toBe("Web");
  });

  it("keeps the names of the other platforms", () => {
    expect(platformDisplayName("youtube", "https://example.com")).toBe("YouTube");
    expect(platformDisplayName("course:hotmart")).toBe("Hotmart");
  });
});
