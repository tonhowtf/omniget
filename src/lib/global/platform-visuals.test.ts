import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { detectPlatformIdFromUrl, platformVisual } from "./platform-visuals";

const STATIC_DIR = path.resolve(import.meta.dirname, "../../../static");

const KNOWN_PLATFORMS = [
  "hotmart",
  "udemy",
  "branas",
  "100tasks",
  "entregadigital",
  "fisicacomrenatobrito",
  "ggcheckout",
  "tle-eliminators",
  "courseflix",
  "bunkr",
  "rocketseat",
  "teachable",
  "kajabi",
  "skool",
  "gumroad",
];

describe("platform-visuals", () => {
  it("resolves an authentic local logo asset on disk for every known platform", () => {
    for (const id of KNOWN_PLATFORMS) {
      const visual = platformVisual(id);
      expect(visual.logoSrc, `missing logoSrc for ${id}`).toBeTruthy();
      const assetPath = path.join(STATIC_DIR, visual.logoSrc!.replace(/^\//, ""));
      expect(fs.existsSync(assetPath), `missing logo file ${assetPath}`).toBe(true);
      expect(fs.statSync(assetPath).size, `empty logo file ${assetPath}`).toBeGreaterThan(200);
    }
  });

  it("ships all four custom Loop notification stickers in static/icons/notifications", () => {
    for (const kind of ["success", "error", "info", "warning"]) {
      const assetPath = path.join(STATIC_DIR, "icons", "notifications", `${kind}.webp`);
      expect(fs.existsSync(assetPath), `missing notification sticker ${assetPath}`).toBe(true);
      expect(fs.statSync(assetPath).size).toBeGreaterThan(1000);
    }
  });

  it("detects platform IDs from pasted course and site URLs", () => {
    expect(detectPlatformIdFromUrl("https://consumer.hotmart.com/purchase")).toBe("hotmart");
    expect(detectPlatformIdFromUrl("https://www.udemy.com/course/rust/")).toBe("udemy");
    expect(detectPlatformIdFromUrl("app.branas.io/public/login")).toBe("branas");
    expect(detectPlatformIdFromUrl("https://reservatoriodedopamina.entregadigital.app.br/login")).toBe("entregadigital");
    expect(detectPlatformIdFromUrl("https://dashboard.tle-eliminators.com/")).toBe("tle-eliminators");
    expect(detectPlatformIdFromUrl("https://bunkr.si/a/abc123")).toBe("bunkr");
    expect(detectPlatformIdFromUrl("not a url")).toBeNull();
  });
});
