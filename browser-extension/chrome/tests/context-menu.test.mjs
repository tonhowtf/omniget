import test from "node:test";
import assert from "node:assert/strict";
import { isContextMenuId, isDraftMenuId, urlsForMenuClick } from "../src/context-menu.js";

test("draft Save As context menu is recognized and resolves target URL", () => {
  assert.equal(isContextMenuId("omniget-download-draft"), true);
  assert.equal(isDraftMenuId("omniget-download-draft"), true);
  assert.equal(isDraftMenuId("omniget-download"), false);

  assert.deepEqual(
    urlsForMenuClick({ menuItemId: "omniget-download-draft", linkUrl: "https://example.com/file.iso" }),
    ["https://example.com/file.iso"]
  );
});
