import { describe, expect, it } from "vitest";
import { engineDependencies, installationError } from "./engine-dependencies";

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

  it("shows the trusted file picker instead of a Windows policy code", () => {
    const t = (key: string, vars?: Record<string, unknown>) =>
      key === "settings.dependencies.pick_custom_file" ? "Escolher arquivo" : `${key} ${vars?.pick_file}`;
    expect(installationError("FFmpeg", "FFMPEG_WINDOWS_APP_CONTROL_BLOCKED", t)).toBe(
      "settings.dependencies.windows_ffmpeg_blocked Escolher arquivo",
    );
  });

  it("preserves the exact error and distinguishes installation from updates", () => {
    const t = (key: string, vars?: Record<string, unknown>) => `${key} ${vars?.msg}`;
    expect(installationError("FFmpeg", new Error("timeout"), t, false, true))
      .toBe("settings.dependencies.install_failed timeout");
    expect(installationError("yt-dlp", "timeout", t, true, true))
      .toBe("settings.dependencies.update_failed timeout");
  });
});
