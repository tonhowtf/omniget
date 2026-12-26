import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { beforeEach, describe, expect, it, vi } from "vitest";

const readText = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({ readText }));

import { clipboardText } from "./clipboard-text";

describe("reading the clipboard", () => {
  beforeEach(() => readText.mockReset());

  it("gives the text, or nothing when there is no text", async () => {
    readText.mockResolvedValueOnce("https://example.com");
    expect(await clipboardText()).toBe("https://example.com");
    readText.mockResolvedValueOnce(null);
    expect(await clipboardText()).toBe("");
    readText.mockRejectedValueOnce(new Error("no text on the clipboard"));
    expect(await clipboardText()).toBe("");
  });

  it("never asks the webview, which would open a menu and stop the app", () => {
    const files = readdirSync("src", { recursive: true, encoding: "utf8" })
      .filter((file) => /\.(ts|svelte)$/.test(file) && !file.endsWith(".test.ts") && !file.endsWith("clipboard-text.ts"));
    expect(files.length).toBeGreaterThan(500);
    const asking = files.filter((file) => /clipboard\??\.read(Text)?\(/.test(readFileSync(join("src", file), "utf8")));
    expect(asking).toEqual([]);
  });
});
