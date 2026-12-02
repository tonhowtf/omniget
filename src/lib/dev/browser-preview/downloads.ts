import { emit } from "@tauri-apps/api/event";

type Args = Record<string, unknown>;

type PreviewQueueItem = {
  id: number;
  url: string;
  platform: string;
  title: string;
  status: { type: string; data?: unknown };
  percent: number | null;
  speed_bytes_per_sec: number;
  downloaded_bytes: number;
  total_bytes: number | null;
  file_path: string | null;
  file_size_bytes: number | null;
  file_count: number | null;
  thumbnail_url: string | null;
  kind?: string;
  eta_seconds?: number | null;
  quality?: string | null;
  download_mode?: string | null;
  author?: string | null;
  duration_seconds?: number | null;
  phase?: string | null;
};

function initialDemoQueue(): PreviewQueueItem[] {
  return [
    {
      id: 101,
      url: "https://www.youtube.com/watch?v=demoActive1",
      platform: "youtube",
      title: "Building Local-First Desktop Apps with Rust & Tauri 2",
      status: { type: "Active" },
      percent: 64.2,
      speed_bytes_per_sec: 8_420_000,
      downloaded_bytes: 94_000_000,
      total_bytes: 146_400_000,
      file_path: null,
      file_size_bytes: null,
      file_count: 1,
      thumbnail_url: null,
      kind: "video",
      eta_seconds: 6,
      quality: "1080p",
      download_mode: "video",
      author: "OmniGet Lab",
      duration_seconds: 1245,
      phase: "downloading",
    },
    {
      id: 102,
      url: "https://www.youtube.com/watch?v=demoFailed1",
      platform: "youtube",
      title: "Private Live Stream Recording (403 Forbidden)",
      status: { type: "Error", data: { message: "HTTP Error 403: Forbidden — sign in or refresh cookies" } },
      percent: 12,
      speed_bytes_per_sec: 0,
      downloaded_bytes: 4_100_000,
      total_bytes: 34_000_000,
      file_path: null,
      file_size_bytes: null,
      file_count: 1,
      thumbnail_url: null,
      kind: "video",
      quality: "1080p",
      download_mode: "video",
      author: "Creator Channel",
      phase: "error",
    },
    {
      id: 103,
      url: "https://instagram.com/reel/demoFailed2",
      platform: "instagram",
      title: "Design Craft Reel — Broken CDN Segment",
      status: { type: "Error", data: { message: "Connection reset by peer while fetching HLS fragment 14/22" } },
      percent: 58,
      speed_bytes_per_sec: 0,
      downloaded_bytes: 11_200_000,
      total_bytes: 19_300_000,
      file_path: null,
      file_size_bytes: null,
      file_count: 1,
      thumbnail_url: null,
      kind: "video",
      quality: "best",
      download_mode: "video",
      author: "@uizze",
      phase: "error",
    },
    {
      id: 104,
      url: "https://www.youtube.com/watch?v=demoDone1",
      platform: "youtube",
      title: "Svelte 5 Runes Deep Dive — Fine-Grained Reactivity",
      status: { type: "Complete" },
      percent: 100,
      speed_bytes_per_sec: 0,
      downloaded_bytes: 82_500_000,
      total_bytes: 82_500_000,
      file_path: "/preview/Downloads/Svelte 5 Runes Deep Dive.mp4",
      file_size_bytes: 82_500_000,
      file_count: 1,
      thumbnail_url: null,
      kind: "video",
      quality: "1080p",
      download_mode: "video",
      author: "Svelte Society",
      duration_seconds: 910,
      phase: "complete",
    },
    {
      id: 105,
      url: "https://vimeo.com/987654321",
      platform: "vimeo",
      title: "Motion Principles in Desktop Interfaces",
      status: { type: "Queued" },
      percent: 0,
      speed_bytes_per_sec: 0,
      downloaded_bytes: 0,
      total_bytes: null,
      file_path: null,
      file_size_bytes: null,
      file_count: 1,
      thumbnail_url: null,
      kind: "video",
      quality: "best",
      download_mode: "video",
      phase: "queued",
    },
  ];
}

let queueItems: PreviewQueueItem[] | null = null;

function ensureQueue(): PreviewQueueItem[] {
  if (queueItems !== null) return queueItems;
  const demo = typeof location !== "undefined" && new URLSearchParams(location.search).get("demo") === "queue";
  queueItems = demo ? initialDemoQueue() : [];
  return queueItems;
}

function broadcast() {
  void emit("queue-state-update", [...ensureQueue()]);
}

export const downloadsFixtures: Record<string, (args: Args) => unknown> = {
  check_cookie_error: () => false,
  get_download_queue: () => [...ensureQueue()],
  get_download_history: () => [],
  clear_download_history: () => null,
  clear_finished_downloads: () => {
    queueItems = ensureQueue().filter((i) => i.status.type !== "Complete" && i.status.type !== "Error");
    broadcast();
    return "Finished downloads cleared";
  },
  clear_all_downloads: () => {
    const count = ensureQueue().length;
    queueItems = [];
    broadcast();
    return count;
  },
  remove_download: ({ downloadId }) => {
    queueItems = ensureQueue().filter((i) => i.id !== Number(downloadId));
    broadcast();
    return "Download removed";
  },
  cancel_generic_download: ({ downloadId }) => {
    queueItems = ensureQueue().filter((i) => i.id !== Number(downloadId));
    broadcast();
    return "Download cancelled";
  },
  pause_download: ({ downloadId }) => {
    queueItems = ensureQueue().map((i) => (i.id === Number(downloadId) ? { ...i, status: { type: "Paused" }, speed_bytes_per_sec: 0 } : i));
    broadcast();
    return null;
  },
  resume_download: ({ downloadId }) => {
    queueItems = ensureQueue().map((i) => (i.id === Number(downloadId) ? { ...i, status: { type: "Active" } } : i));
    broadcast();
    return null;
  },
  retry_download: ({ downloadId }) => {
    queueItems = ensureQueue().map((i) => (i.id === Number(downloadId) ? { ...i, status: { type: "Queued" }, percent: 0 } : i));
    broadcast();
    return null;
  },
  pause_all_downloads: () => {
    queueItems = ensureQueue().map((i) => (i.status.type === "Active" ? { ...i, status: { type: "Paused" }, speed_bytes_per_sec: 0 } : i));
    broadcast();
    return 1;
  },
  resume_all_downloads: () => {
    queueItems = ensureQueue().map((i) => (i.status.type === "Paused" ? { ...i, status: { type: "Active" } } : i));
    broadcast();
    return 1;
  },
};
