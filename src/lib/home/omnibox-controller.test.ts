import { describe, expect, it } from "vitest";
import { failedBatchUrls, inputFromPrefill, instagramLinkHint, isUrl, selectionBlocked } from "./omnibox-controller";

describe("instagramLinkHint", () => {
  const link = { platform: "instagram", content_type: "unsupported", content_id: null, supported: false };

  it("distinguishes an invalid link from Stories and unsupported sites", () => {
    expect(instagramLinkHint(link)).toBe("errors.unsupported_url");
    expect(instagramLinkHint({ ...link, content_type: "story" })).toBe("omnibox.instagram_story_unsupported");
    expect(instagramLinkHint({ ...link, platform: "generic" })).toBeUndefined();
    expect(instagramLinkHint({ ...link, content_type: "unknown", supported: true })).toBeUndefined();
  });
});

describe("isUrl", () => {
  it("recognizes a dropped torrent even with an uppercase extension", () => {
    expect(isUrl("/tmp/Film one.TORRENT")).toBe(true);
  });
});

describe("inputFromPrefill", () => {
  const url = "https://example.org/video";

  it.each(["deep-link", "extension", "command-line", ""])("does not treat a %s prefill as a paste", (source) => {
    expect(inputFromPrefill({ action: "prefill", source, url })).toEqual({ url, pasted: false });
  });

  it("preserves explicit clipboard pastes and ignores queued downloads", () => {
    expect(inputFromPrefill({ action: "prefill", source: "clipboard", url })).toEqual({ url, pasted: true });
    expect(inputFromPrefill({ action: "queued", source: "clipboard", url })).toBeNull();
  });
});

describe("selectionBlocked", () => {
  it("blocks keyboard and automatic submissions while the file list is loading", () => {
    expect(selectionBlocked(true, 0, 0)).toBe(true);
  });

  it("blocks an empty selection, preserving fallback for a link with no known entries", () => {
    expect(selectionBlocked(false, 3, 0)).toBe(true);
    expect(selectionBlocked(false, 3, 2)).toBe(false);
    expect(selectionBlocked(false, 0, 0)).toBe(false);
    expect(selectionBlocked(false, 0, 0, true)).toBe(true);
  });
});

describe("failedBatchUrls", () => {
  it("keeps only rejected downloads in the original order for retry", () => {
    const failed = { status: "rejected", reason: "offline" } as const;
    const ok = { status: "fulfilled", value: { id: 12 } } as const;
    expect(failedBatchUrls(["a", "b", "c"], [failed, ok, failed])).toEqual(["a", "c"]);
    expect(failedBatchUrls(["a", "b"], [failed, failed])).toEqual(["a", "b"]);
    expect(failedBatchUrls(["a"], [ok])).toEqual([]);
  });
});
