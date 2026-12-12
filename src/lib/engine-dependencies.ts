export function engineDependencies<T extends { name: string }>(rows: T[]): T[] | null {
  const ytdlp = rows.find((row) => row.name === "yt-dlp");
  const ffmpeg = rows.find((row) => row.name === "FFmpeg");
  return ytdlp && ffmpeg ? [ytdlp, ffmpeg] : null;
}

export function installationError(
  name: string,
  error: unknown,
  t: (key: string, vars?: Record<string, unknown>) => string,
  updating = false,
  mac = false,
): string {
  const msg = error instanceof Error ? error.message : String(error);
  if (msg === "FFMPEG_WINDOWS_APP_CONTROL_BLOCKED") {
    return t("settings.dependencies.windows_ffmpeg_blocked", {
      pick_file: t("settings.dependencies.pick_custom_file"),
    });
  }
  const brew = name === "FFmpeg" ? "ffmpeg" : name === "yt-dlp" ? "yt-dlp" : "";
  const key = updating ? "settings.dependencies.update_failed"
    : mac && brew ? "settings.dependencies.install_failed"
    : "settings.dependencies.install_failed_retry";
  return t(key, { name, msg, brew });
}
