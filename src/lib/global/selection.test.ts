import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

// Regression test for #612. Both onSelectIds handlers in the Courses page must add the
// shown ids to the current selection. On the old code they were `selected = new Set(ids)`,
// which dropped the items selected in other tabs. This reads the page source so the test
// fails on that wiring itself, not on a missing module.
const page = readFileSync("src/routes/(downloader)/global/+page.svelte", "utf8");

describe("Courses Select shown wiring", () => {
  it("onSelectIds merges into the existing selection on every tab", () => {
    const handlers = [...page.matchAll(/onSelectIds=\{[^}]*\}/g)].map((m) => m[0]);
    expect(handlers.length).toBeGreaterThanOrEqual(2);
    for (const handler of handlers) {
      expect(
        handler,
        "onSelectIds must merge into the selection (addToSelection), not replace it",
      ).toContain("addToSelection(selected, ids)");
    }
  });
});
