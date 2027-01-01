import { blockedByWindows } from "./engine-dependencies";
import { workerErrorKind } from "./home/friendly-error";

const BACKEND_ERROR_MAP: Record<string, string> = {
  "rune pages are full": "league.runes_full",
  "Video requires login. Use browser cookies or try another URL.":
    "errors.login_required",
  "This video requires login. Import cookies for this site in Settings → Cookies, then retry.":
    "errors.login_required",
  "Server returned error 429 (too many requests). Try again later.":
    "errors.rate_limited",
  "Access denied (403). The video may be private or region-restricted.":
    "errors.access_denied",
  "Video extraction failed. Update yt-dlp or try again.":
    "errors.extraction_failed",
  "Requested format is not available. The download will retry with a compatible format.":
    "errors.format_unavailable",
  "Video unavailable or removed.": "errors.video_unavailable",
  "This video is private.": "errors.video_private",
  "Video blocked due to copyright.": "errors.copyright_blocked",
  "Video restricted in your region.": "errors.geo_restricted",
  "Connection timed out. Check your internet and try again.":
    "errors.connection_timeout",
  "FFmpeg not found. Install FFmpeg to download this format.":
    "errors.ffmpeg_missing",
  "ffprobe not found. FFmpeg is made of two programs and this one is missing. Install both in Settings.":
    "errors.ffprobe_missing",
  "Unsupported URL. Check that the link is correct.": "errors.unsupported_url",
  "Failed to access the page. Check the link and your connection.":
    "errors.page_access_failed",
  "No video formats found for this link.": "errors.no_formats",
  "Playlist selection unavailable. Reload the playlist.": "omnibox.playlist_empty",
  "Playlist empty or unavailable": "omnibox.playlist_empty",
  "TikTok is blocking requests. Try again in a few minutes.":
    "errors.tiktok_blocked",
  "Download timeout — no data received for 30 seconds":
    "errors.download_timeout",
  "Write error (disk full?)": "errors.disk_full",
  "Console encoding error (non-UTF-8 locale). Update yt-dlp in Settings → Dependencies, or run `chcp 65001` in a terminal and reopen the app.":
    "errors.console_encoding",
  "yt-dlp extractor is broken for this site. Update yt-dlp in Settings → Dependencies, then retry.":
    "errors.extractor_broken",
  "The downloaded file is missing or empty. Check free disk space and your antivirus history. Keep protection on and leave blocked files in quarantine.":
    "errors.output_missing",
  "Download reported success but the file is missing or empty. Check disk space and antivirus exclusions, then retry.":
    "errors.output_missing",
  "Downloaded streams are DRM-protected and cannot be merged. This content is not supported.":
    "errors.drm_protected",
  "The owner of this site asked OmniGet not to support it.":
    "errors.platform_opted_out",
  "Facebook did not show this post without a login. Import cookies for this site in Settings → Cookies, then retry.":
    "errors.facebook_login",
  "SOURCE_TIMEOUT": "errors.connection_timeout",
  "This link is a direct file and has no thumbnail to save.":
    "errors.no_thumbnail_direct_file",
};

const POSTPROCESS_STEP =
  /Post-processing failed at the (\w+) step \((open_input|generic)\): ([^()]*(?:\([^()]*\)[^()]*)*)\)?$/;
const ARCHIVE_INVALID_LINE = /^ArchiveInvalidLine\|(\d+)\|(.*)$/;

const CONNECTION_CAUSES: [string, RegExp][] = [
  ["errors.conn_proxy", /proxy|socks|tunnel/],
  ["errors.conn_certificate", /certificate|handshake|unknownissuer/],
  ["errors.conn_dns", /dns error|failed to lookup|name resolution|getaddrinfo/],
  ["errors.conn_refused", /refused|reset by peer|forcibly closed|os error (54|61|104|111|10054|10061)\b/],
];
const FOLDER_ERROR = /^Cannot write to "(.+)": .+ Choose another folder\.$/s;

function connectionCause(lower: string): string | null {
  if (!lower.includes("error sending request") && !lower.includes("download stream error")) return null;
  const causes = lower.replace(/\(?https?:\/\/\S+/g, "");
  return CONNECTION_CAUSES.find(([, re]) => re.test(causes))?.[0] ?? null;
}

export function translateBackendError(
  msg: string,
  t: (key: string) => string,
  tWithValues?: (key: string, vars: Record<string, string | number>) => string
): string {
  if (!msg) return t("common.unknown_error");

  if (msg.startsWith("PathTooLong|")) {
    const parts = msg.split("|");
    const limit = Number(parts[1] ?? 0);
    const current = Number(parts[2] ?? 0);
    if (tWithValues) {
      return tWithValues("errors.path_too_long", { limit, current });
    }
    return t("errors.path_too_long");
  }

  const step = POSTPROCESS_STEP.exec(msg);
  if (step) {
    const stepName = t(`errors.postprocess_step_name.${step[1]}`);
    const advice = t(`errors.postprocess_advice.${step[2]}`);
    if (tWithValues) {
      return tWithValues("errors.postprocess_step", { step: stepName, advice, detail: step[3] });
    }
    return `${stepName}: ${step[3]}. ${advice}`;
  }

  const archive = ARCHIVE_INVALID_LINE.exec(msg);
  if (archive) {
    if (tWithValues) {
      return tWithValues("errors.archive_invalid_line", { line: archive[1], content: archive[2] });
    }
    return `${t("errors.archive_invalid")} (${archive[1]}: ${archive[2]})`;
  }
  if (msg === "ArchiveTooLarge") return t("errors.archive_too_large");

  const stripped = msg.replace(/^Failed to get formats:\s*/, "").trim();

  const key = BACKEND_ERROR_MAP[stripped];
  if (key) return t(key);

  const worker = workerErrorKind(stripped);
  if (worker) return `${t(`omnibox.err.${worker}.title`)} ${t(`omnibox.err.${worker}.body`)}`;

  if (stripped.startsWith("BOT_CHECK")) return t("errors.bot_check");

  const folder = FOLDER_ERROR.exec(stripped);
  if (folder && tWithValues) return tWithValues("errors.folder_refused", { path: folder[1] });

  const blocked = blockedByWindows(stripped, tWithValues ? (k, vars) => tWithValues(k, vars ?? {}) : t);
  if (blocked) return blocked;

  const lower = stripped.toLowerCase();
  const cause = connectionCause(lower);
  if (cause) return t(cause);
  if (lower.includes("ffprobe not found. ffmpeg is made of two programs")) return t("errors.ffprobe_missing");
  if (lower.includes("could not copy") && lower.includes("cookie")) return t("errors.cookie_database");
  if (lower.includes("size mismatch")) return t("errors.size_mismatch");
  if (lower.includes("disk full") || lower.includes("write error")) return t("errors.disk_full");
  if (lower.includes("tiktok") && lower.includes("blocking")) return t("errors.tiktok_blocked");
  if (lower.includes("download reported success but no matching file"))
    return t("errors.console_encoding");
  if (lower.includes("invalid data found when processing input") || lower.includes("drm-protected"))
    return t("errors.drm_protected");

  return stripped || msg;
}
