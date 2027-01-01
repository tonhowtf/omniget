import { currentOs } from "../platform";

type WorkerErrorKind = "worker_files" | "worker_platform" | "worker_missing";

export type ErrorKind =
  | WorkerErrorKind
  | "login"
  | "age"
  | "geo"
  | "removed"
  | "rate"
  | "network"
  | "unsupported"
  | "ffmpeg"
  | "ffmpeg_missing"
  | "folder"
  | "slow"
  | "generic";

const RULES: [ErrorKind, RegExp][] = [
  ["age", /age[- ]restricted|confirm your age|inappropriate for some users/i],
  ["login", /private video|sign in|log ?in required|login required|log in to|logged[- ]in|without a login|redirected to login|registered users|members[- ]only|cookies/i],
  ["geo", /available in your country|geo[- ]?restrict|geo[- ]?block|your region/i],
  ["rate", /\b429\b|too many requests|rate[- ]?limit(?!s, an expired)/i],
  ["unsupported", /unsupported url|no suitable extractor/i],
  ["slow", /yt-dlp --version timed out|took too long to answer/i],
  ["folder", /^(?!.*(failed to (start|spawn) yt-dlp)).*(permission denied|access is denied|\(os error (5|13)\)|read-only file system|not allowed to write in this folder)/is],
  ["ffmpeg_missing", /ffmpeg not found|ffmpeg is required for this download/i],
  ["ffmpeg", /ffmpeg|ffprobe|merging formats|postprocess/i],
  ["removed", /video unavailable|has been removed|was deleted|does not exist|\b404\b|no longer available/i],
  ["network", /timed out|timeout|connection (refused|reset|aborted)|network is unreachable|getaddrinfo|name resolution|ssl/i],
];

export function workerErrorKind(raw: string): WorkerErrorKind | null {
  const code = /\b(WORKER_DEPENDENCY_FILES_UNAVAILABLE|EXECUTION_ISOLATION_REQUIRED|WORKER_UNAVAILABLE)\b/.exec(raw)?.[1];
  if (!code) return null;
  if (currentOs() !== "macos") return "worker_platform";
  return code === "WORKER_DEPENDENCY_FILES_UNAVAILABLE" ? "worker_files" : "worker_missing";
}

export function classifyError(raw: string): ErrorKind {
  const worker = workerErrorKind(raw);
  if (worker) return worker;
  for (const [kind, re] of RULES) {
    if (re.test(raw)) return kind;
  }
  return "generic";
}

export function browserMayHelp(kind: ErrorKind): boolean {
  return kind === "unsupported" || kind === "login" || kind === "generic" || kind === "age";
}
