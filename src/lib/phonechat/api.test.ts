import { describe, expect, it } from "vitest";
import { indexMessages } from "./api";

describe("indexMessages", () => {
  it("keeps the first matching message even when it was deleted", () => {
    const first = { id: "a", deleted: true };
    const duplicate = { id: "a", deleted: false };
    const index = indexMessages([first, duplicate]);

    expect(index.get("a")).toBe(first);
    expect(index.get("missing")).toBeUndefined();
  });

  it("resolves newly loaded quotes without retaining replaced messages", () => {
    const older = { id: "a", text: "Older" };
    const current = { id: "b", text: "Original" };
    const edited = { ...current, text: "Edited" };

    expect(indexMessages([current]).get("a")).toBeUndefined();
    const updated = indexMessages([older, edited]);
    expect(updated.get("a")).toBe(older);
    expect(updated.get("b")).toBe(edited);
  });

  it("reads each message ID only once across repeated hits and misses", () => {
    let reads = 0;
    const messages = Array.from({ length: 80 }, (_, i) => ({
      get id() {
        reads++;
        return String(i);
      },
    }));
    const index = indexMessages(messages);
    for (let i = 0; i < messages.length; i++) {
      expect(index.get(String(i))).toBe(messages[i]);
      expect(index.get("missing")).toBeUndefined();
    }
    expect(reads).toBe(messages.length);
  });
});
