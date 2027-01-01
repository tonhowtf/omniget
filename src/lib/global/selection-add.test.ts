import { describe, expect, it } from "vitest";
import { addToSelection } from "./selection";

describe("addToSelection", () => {
  it("keeps ids selected in other tabs when selecting the shown ids", () => {
    const selected = new Set(["video-1", "video-2", "attachment-1"]);
    const next = addToSelection(selected, ["attachment-2", "attachment-3"]);
    expect([...next].sort()).toEqual(["attachment-1", "attachment-2", "attachment-3", "video-1", "video-2"]);
  });

  it("does not mutate the previous selection", () => {
    const selected = new Set(["video-1"]);
    addToSelection(selected, ["video-2"]);
    expect([...selected]).toEqual(["video-1"]);
  });
});
