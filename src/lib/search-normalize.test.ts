import { describe, expect, it } from "vitest";
import { normalizeSearchText } from "./search-normalize";

describe("normalizeSearchText", () => {
  it("folds Arabic Yeh and Kaf to Persian equivalents while preserving ZWNJ", () => {
    expect(normalizeSearchText("تنظيمات")).toBe(normalizeSearchText("تنظیمات"));
    expect(normalizeSearchText("كليد")).toBe(normalizeSearchText("کلید"));
    expect(normalizeSearchText("می\u200cشود")).toContain("\u200c");
  });

  it("strips Latin diacritics and lowercases", () => {
    expect(normalizeSearchText("Música Áudio")).toBe("musica audio");
  });

  it("keeps Japanese voicing and Lao vowels distinct", () => {
    expect(normalizeSearchText("が")).not.toBe(normalizeSearchText("か"));
    expect(normalizeSearchText("ກິ")).not.toBe(normalizeSearchText("ກ"));
  });
});
