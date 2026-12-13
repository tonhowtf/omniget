import { formatBytes } from "./format-size.js";

export function formatSpeed(bytesPerSec) {
  const rate = Number(bytesPerSec);
  if (!Number.isFinite(rate) || rate <= 0) return "";
  return `${formatBytes(rate)}/s`;
}

export function formatEta(seconds) {
  const s = Math.floor(Number(seconds));
  if (!Number.isFinite(s) || s <= 0) return "";
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m ${r}s`;
  return `${r}s`;
}

export function queueStatusCategory(statusType) {
  switch (statusType) {
    case "Active":
    case "Queued":
    case "Paused":
      return "active";
    case "Complete":
      return "done";
    case "Error":
    case "Cancelled":
      return "failed";
    default:
      return "active";
  }
}

export function normalizeQueueItem(raw) {
  const item = raw && typeof raw === "object" ? raw : {};
  const statusType = typeof item.status === "string"
    ? item.status
    : (item.status?.type || "Queued");
  const errorMessage = typeof item.status?.message === "string" ? item.status.message : "";
  const speedBytesPerSec = Number(item.speed_bytes_per_sec) || 0;
  const downloadedBytes = Number(item.downloaded_bytes) || 0;
  const totalBytes =
    (typeof item.total_bytes === "number" && item.total_bytes > 0 ? item.total_bytes : null) ??
    (typeof item.file_size_bytes === "number" && item.file_size_bytes > 0 ? item.file_size_bytes : null) ??
    0;
  const etaSeconds =
    typeof item.eta_seconds === "number" && Number.isFinite(item.eta_seconds) && item.eta_seconds > 0
      ? item.eta_seconds
      : null;
  const segments = Array.isArray(item.segments) ? item.segments : [];
  let percent = Number(item.percent);
  if (!Number.isFinite(percent)) {
    if (statusType === "Complete") percent = 100;
    else if (totalBytes > 0 && downloadedBytes > 0) percent = (downloadedBytes / totalBytes) * 100;
    else percent = 0;
  }
  percent = Math.max(0, Math.min(100, percent));

  return {
    id: item.id,
    url: item.url || "",
    title: item.title || item.url || `#${item.id ?? ""}`,
    platform: item.platform || "",
    statusType,
    category: queueStatusCategory(statusType),
    errorMessage,
    percent,
    speedBytesPerSec,
    downloadedBytes,
    totalBytes,
    etaSeconds,
    segmentCount: segments.length,
    filePath: item.file_path || null,
  };
}

export function formatQueueItemMeta(normalized) {
  const parts = [];
  if (normalized.statusType === "Active") {
    const speed = formatSpeed(normalized.speedBytesPerSec);
    if (speed) parts.push(speed);
    if (normalized.totalBytes > 0 && normalized.downloadedBytes > 0) {
      parts.push(`${formatBytes(normalized.downloadedBytes)} / ${formatBytes(normalized.totalBytes)}`);
    } else if (normalized.totalBytes > 0) {
      parts.push(formatBytes(normalized.totalBytes));
    } else if (normalized.downloadedBytes > 0) {
      parts.push(formatBytes(normalized.downloadedBytes));
    }
    const eta = formatEta(normalized.etaSeconds);
    if (eta) parts.push(eta);
    if (normalized.percent > 0) parts.push(`${Math.round(normalized.percent)}%`);
    if (normalized.segmentCount > 1) parts.push(`${normalized.segmentCount} conn`);
  } else if (normalized.statusType === "Paused") {
    if (normalized.totalBytes > 0 && normalized.downloadedBytes > 0) {
      parts.push(`${formatBytes(normalized.downloadedBytes)} / ${formatBytes(normalized.totalBytes)}`);
    } else if (normalized.totalBytes > 0) {
      parts.push(formatBytes(normalized.totalBytes));
    }
    if (normalized.percent > 0) parts.push(`${Math.round(normalized.percent)}%`);
  } else if (normalized.statusType === "Complete") {
    const size = normalized.totalBytes || normalized.downloadedBytes;
    if (size > 0) parts.push(formatBytes(size));
    if (normalized.platform) parts.push(normalized.platform);
  } else if (normalized.statusType === "Error") {
    if (normalized.errorMessage) parts.push(normalized.errorMessage);
    else if (normalized.totalBytes > 0) parts.push(formatBytes(normalized.totalBytes));
  } else {
    if (normalized.totalBytes > 0) parts.push(formatBytes(normalized.totalBytes));
    if (normalized.platform) parts.push(normalized.platform);
  }
  return parts.join(" · ");
}

export function summarizeQueueCounts(items) {
  const counts = { all: 0, active: 0, running: 0, done: 0, failed: 0 };
  if (!Array.isArray(items)) return counts;
  for (const raw of items) {
    const n = raw?.statusType ? raw : normalizeQueueItem(raw);
    counts.all++;
    if (n.category === "active") counts.active++;
    if (n.statusType === "Active") counts.running++;
    if (n.category === "done") counts.done++;
    if (n.category === "failed") counts.failed++;
  }
  return counts;
}

export function filterQueueItems(items, { filter = "all", query = "" } = {}) {
  const normalized = (Array.isArray(items) ? items : []).map((i) =>
    i?.statusType ? i : normalizeQueueItem(i)
  );
  const q = String(query || "").trim().toLowerCase();
  return normalized.filter((item) => {
    if (filter !== "all" && item.category !== filter) return false;
    if (q) {
      const haystack = `${item.title} ${item.url} ${item.platform}`.toLowerCase();
      if (!haystack.includes(q)) return false;
    }
    return true;
  });
}

export function chooseInitialPopupTab({
  hasCourse = false,
  hasKnownPlatform = false,
  hasMedia = false,
  activeDownloadCount = 0,
} = {}) {
  if (hasCourse || hasKnownPlatform || hasMedia) return "page";
  if (activeDownloadCount > 0) return "downloads";
  return "page";
}

export function formatDeclinedBanner(declined) {
  if (!declined || typeof declined !== "object") return "";
  const name = declined.name ? `"${declined.name}"` : "download";
  const why = declined.why || declined.reason || "kept in browser";
  return `Left ${name} to browser — ${why}`;
}
