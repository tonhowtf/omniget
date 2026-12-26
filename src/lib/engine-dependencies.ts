export function engineDependencies<T extends { name: string }>(rows: T[]): T[] | null {
  const ytdlp = rows.find((row) => row.name === "yt-dlp");
  const ffmpeg = rows.find((row) => row.name === "FFmpeg");
  return ytdlp && ffmpeg ? [ytdlp, ffmpeg] : null;
}

export function localToolPath(input: string, windows: boolean): string | null {
  if (/[\r\n\0]/.test(input)) return null;
  let path = input.trim();
  if (path.length > 1 && (path[0] === '"' || path[0] === "'") && path.at(-1) === path[0]) {
    path = path.slice(1, -1);
  }
  if (windows) {
    if (!/^[a-z]:[\\/][^\\/:*?"<>|]/i.test(path) || /[:*?"<>|]/.test(path.slice(2))) return null;
  } else if (!/^\/[^/]/.test(path)) {
    return null;
  }
  return /[\\/]$/.test(path) ? null : path;
}

export function blockedByWindows(
  msg: string,
  t: (key: string, vars?: Record<string, string>) => string,
): string | null {
  if (!/^(FFMPEG|YTDLP)_WINDOWS_APP_CONTROL_BLOCKED$|\(os error 4551\)/.test(msg)) return null;
  const tool = /yt-?dlp/i.test(msg) ? "ytdlp" : "ffmpeg";
  return t(`settings.dependencies.windows_${tool}_blocked`, {
    pick_file: t("settings.dependencies.pick_custom_file"),
  });
}

export function installationError(
  name: string,
  error: unknown,
  t: (key: string, vars?: Record<string, unknown>) => string,
  updating = false,
  mac = false,
): string {
  const msg = error instanceof Error ? error.message : String(error);
  const blocked = blockedByWindows(msg, t);
  if (blocked) return blocked;
  const brew = name === "FFmpeg" ? "ffmpeg" : name === "yt-dlp" ? "yt-dlp" : "";
  const key = updating ? "settings.dependencies.update_failed"
    : mac && brew ? "settings.dependencies.install_failed"
    : "settings.dependencies.install_failed_retry";
  return t(key, { name, msg, brew });
}
