import { describe, expect, it } from "vitest";
import { engineDependencies } from "./engine-dependencies";

describe("download engine dependencies", () => {
  const ytdlp = { name: "yt-dlp", installed: true, version: "2026.12.06" };
  const ffmpeg = { name: "FFmpeg", installed: false, version: null };

  it("keeps the IPC spelling of FFmpeg when only yt-dlp is installed", () => {
    const rows = engineDependencies([ytdlp, ffmpeg, { ...ffmpeg, name: "Deno" }]);
    expect(rows?.filter((row) => !row.installed)).toEqual([ffmpeg]);
  });

  it("does not report the engine ready after an incomplete check", () => {
    expect(engineDependencies([])).toBeNull();
    expect(engineDependencies([ytdlp])).toBeNull();
    expect(engineDependencies([ffmpeg])).toBeNull();
  });

  it("keeps both missing tools in install order", () => {
    const missing = { ...ytdlp, installed: false, version: null };
    expect(engineDependencies([ffmpeg, missing])).toEqual([missing, ffmpeg]);
  });
});
