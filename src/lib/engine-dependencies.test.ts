import { describe, expect, it } from "vitest";
import { engineDependencies, installationError, localToolPath } from "./engine-dependencies";

describe("download engine dependencies", () => {
  it("accepts an extensionless executable and quoted local paths without splitting spaces", () => {
    expect(localToolPath("/usr/local/bin/yt-dlp", false)).toBe("/usr/local/bin/yt-dlp");
    expect(localToolPath(" '/My Tools/ffmpeg' ", false)).toBe("/My Tools/ffmpeg");
    expect(localToolPath('"C:\\Program Files\\ffmpeg.exe"', true)).toBe("C:\\Program Files\\ffmpeg.exe");
  });

  it("rejects nonlocal or ambiguous paths before asking the app to verify a tool", () => {
    for (const path of ["yt-dlp", "~/bin/ffmpeg", "file:///tmp/tool", "//server/tool", "/usr/bin/", "/bin/foo\n/bar"]) {
      expect(localToolPath(path, false)).toBeNull();
    }
    for (const path of ["C:yt-dlp", "\\\\server\\tools\\ffmpeg.exe", "C:\\tools\\file:stream", "https://example.org/app"]) {
      expect(localToolPath(path, true)).toBeNull();
    }
  });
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
    expect(installationError("yt-dlp", "YTDLP_WINDOWS_APP_CONTROL_BLOCKED", t)).toBe(
      "settings.dependencies.windows_ytdlp_blocked Escolher arquivo",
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
