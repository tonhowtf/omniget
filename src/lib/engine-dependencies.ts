export function engineDependencies<T extends { name: string }>(rows: T[]): T[] | null {
  const ytdlp = rows.find((row) => row.name === "yt-dlp");
  const ffmpeg = rows.find((row) => row.name === "FFmpeg");
  return ytdlp && ffmpeg ? [ytdlp, ffmpeg] : null;
}
