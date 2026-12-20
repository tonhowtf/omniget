import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { goto } from "$app/navigation";
import { get } from "svelte/store";
import { t } from "$lib/i18n";
import { workerErrorKind } from "$lib/home/friendly-error";
import {
  canRetryLocally,
  syncQueueState,
  upsertGenericProgress,
} from "./download-store.svelte";
import { showToast, type ToastAction } from "./toast-store.svelte";
import { setMediaPreview } from "./media-preview-store.svelte";
import { addLog } from "./debug-store.svelte";
import { recordDownloadComplete } from "./download-stats.svelte";
import { playDownloadCompleteSound } from "$lib/download-sound";
import { rpcSyncIdleStats } from "$lib/rpc";

async function notifyComplete(title: string) {
  try {
    const n = await import("@tauri-apps/plugin-notification");
    let granted = await n.isPermissionGranted();
    if (!granted) {
      granted = (await n.requestPermission()) === "granted";
    }
    if (granted) {
      const tr = get(t);
      n.sendNotification({
        title: tr("toast.download_complete_title") as string,
        body: tr("toast.download_complete", { name: title }) as string,
      });
    }
  } catch {
  }
}

type QueueItemInfo = {
  id: number;
  url: string;
  platform: string;
  title: string;
  status: { type: string; data?: unknown };
  percent: number;
  speed_bytes_per_sec: number;
  downloaded_bytes: number;
  total_bytes: number | null;
  file_path: string | null;
  file_size_bytes: number | null;
  file_count: number | null;
  thumbnail_url: string | null;
  eta_seconds?: number | null;
};

type QueueItemProgressPayload = {
  id: number;
  title: string;
  platform: string;
  percent: number | null;
  speed_bytes_per_sec: number;
  downloaded_bytes: number;
  total_bytes: number | null;
  phase: string;
  eta_seconds?: number | null;
  stream?: import("./download-store.svelte").StreamInfo | null;
  fragment_index?: number | null;
  fragment_count?: number | null;
  planned_formats?: string[] | null;
  peers?: number | null;
  segments?: import("./download-store.svelte").SegmentProgress[] | null;
};

const loggedQueueTerminal = new Set<number>();
const queueToastEligibleIds = new Set<number>();
const seenGenericIds = new Set<number>();
let queueStateInitialized = false;
export const queueDataReady = () => queueStateInitialized;

let throttleTimer: ReturnType<typeof setTimeout> | null = null;
let pendingPayload: QueueItemInfo[] | null = null;

function throttledSyncQueueState(payload: QueueItemInfo[]) {
  pendingPayload = payload;
  if (throttleTimer !== null) return;

  syncQueueState(payload);
  pendingPayload = null;

  throttleTimer = setTimeout(() => {
    throttleTimer = null;
    if (pendingPayload !== null) {
      syncQueueState(pendingPayload);
      pendingPayload = null;
    }
  }, 250);
}

export async function initDownloadListener(): Promise<() => void> {
  const seedInitialQueue = (items: QueueItemInfo[]) => {
    for (const item of items) {
      if (item.status.type === "Complete" || item.status.type === "Error") {
        loggedQueueTerminal.add(item.id);
      } else {
        queueToastEligibleIds.add(item.id);
      }
    }
    queueStateInitialized = true;
  };

  const unlistenQueueState = await listen<QueueItemInfo[]>(
    "queue-state-update",
    (event) => {
      const payload = event.payload;
      if (!queueStateInitialized) {
        seedInitialQueue(payload);
        throttledSyncQueueState(payload);
        return;
      }

      const activeIds = new Set(payload.map((i) => i.id));
      for (const id of loggedQueueTerminal) if (!activeIds.has(id)) loggedQueueTerminal.delete(id);
      for (const id of queueToastEligibleIds) if (!activeIds.has(id)) queueToastEligibleIds.delete(id);
      for (const id of seenGenericIds) if (!activeIds.has(id)) seenGenericIds.delete(id);

      for (const item of payload) {
        if (item.status.type !== "Complete" && item.status.type !== "Error") {
          queueToastEligibleIds.add(item.id);
          continue;
        }
        if (loggedQueueTerminal.has(item.id)) continue;
        if (!queueToastEligibleIds.has(item.id)) {
          loggedQueueTerminal.add(item.id);
          continue;
        }
        if (item.status.type === "Error") {
          loggedQueueTerminal.add(item.id);
          queueToastEligibleIds.delete(item.id);
          const errMsg = typeof item.status.data === "string"
            ? item.status.data
            : (item.status.data as { message?: string } | undefined)?.message;
          addLog("error", "download", `Download error: ${item.title}`, errMsg ?? undefined);
          const tr = get(t);
          const itemId = item.id;
          const worker = workerErrorKind(errMsg ?? "");
          const actions: ToastAction[] = [];
          if (canRetryLocally(item.platform)) {
            actions.push({
              label: tr("downloads.retry"),
              primary: true,
              onClick: async () => {
                await invoke("retry_download", { downloadId: itemId });
              },
            });
          }
          actions.push({
            label: tr("global_dl.see_in_downloads"),
            primary: actions.length === 0,
            onClick: () => { void goto("/downloads"); },
          });
          showToast("error", worker ? tr(`omnibox.err.${worker}.body`) : item.title || item.url, {
            title: worker ? tr(`omnibox.err.${worker}.title`) : tr("toast.download_error_title"),
            thumbnail: item.thumbnail_url,
            actions,
          });
        } else if (item.status.type === "Complete") {
          loggedQueueTerminal.add(item.id);
          queueToastEligibleIds.delete(item.id);
          addLog("info", "download", `Download complete: ${item.title}`, item.file_path ?? undefined);
          const tr = get(t);
          const filePath = item.file_path;
          const actions: ToastAction[] = [];
          if (filePath) {
            actions.push({
              label: tr("downloads.open_file") as string,
              primary: true,
              onClick: async () => {
                await invoke("open_path_default", { path: filePath });
              },
            });
            actions.push({
              label: tr("downloads.open_folder") as string,
              onClick: async () => {
                await invoke("reveal_file", { path: filePath });
              },
            });
          }
          showToast("success", item.title, {
            title: tr("toast.download_complete_title") as string,
            thumbnail: item.thumbnail_url,
            actions,
          });
          playDownloadCompleteSound();
          void notifyComplete(item.title);
          recordDownloadComplete(item.file_size_bytes ?? 0);
          void rpcSyncIdleStats();
        }
      }
      throttledSyncQueueState(payload);
    },
  );

  const unlistenQueueItemProgress = await listen<QueueItemProgressPayload>(
    "queue-item-progress",
    (event) => {
      const d = event.payload;
      if (!seenGenericIds.has(d.id)) {
        seenGenericIds.add(d.id);
        addLog("info", "download", `Download started: ${d.title}`, `Platform: ${d.platform}`);
      }
      queueToastEligibleIds.add(d.id);
      upsertGenericProgress(
        d.id,
        d.title,
        d.platform,
        d.percent,
        d.speed_bytes_per_sec,
        d.downloaded_bytes,
        d.total_bytes,
        d.phase,
        d.eta_seconds ?? null,
        {
          stream: d.stream ?? null,
          fragmentIndex: d.fragment_index ?? null,
          fragmentCount: d.fragment_count ?? null,
          plannedFormats: d.planned_formats ?? null,
          peers: d.peers ?? null,
          segments: d.segments ?? null,
        },
      );
    },
  );

  const unlistenFileCopied = await listen<{ path: string }>(
    "file-copied-to-clipboard",
    () => {
      const tr = get(t);
      showToast("success", tr("toast.file_copied_to_clipboard"));
    },
  );

  const unlistenHotkeyResult = await listen<{ outcome: string; url: string | null }>(
    "hotkey-download-result",
    (event) => {
      const tr = get(t);
      const outcome = event.payload.outcome;
      const ok = outcome === "queued" || outcome === "already_queued";
      showToast(ok ? "success" : "error", tr(`toast.hotkey_${outcome}`));
    },
  );

  const unlistenHotkeyPermission = await listen("hotkey-permission-error", () => {
    const tr = get(t);
    showToast("error", tr("toast.hotkey_permission"), 15000);
  });

  const unlistenMediaPreview = await listen<{
    url: string;
    title: string;
    author: string;
    thumbnail_url: string | null;
    duration_seconds: number | null;
  }>("media-info-preview", (event) => {
    setMediaPreview(event.payload);
  });

  let cookieErrorShown = false;
  const showCookieError = () => {
    if (cookieErrorShown) return;
    cookieErrorShown = true;
    const tr = get(t);
    showToast("error", tr("common.cookie_error_message"), 15000);
    addLog("error", "system", "Cookie access failed - Chrome/Edge cookies are not accessible");
  };

  const unlistenCookieError = await listen("cookie-error", () => {
    showCookieError();
  });

  invoke<boolean>("check_cookie_error")
    .then((hasError) => {
      if (hasError) showCookieError();
    })
    .catch(() => {});

  if (!queueStateInitialized) {
    try {
      const initial = await invoke<QueueItemInfo[]>("get_download_queue");
      if (!queueStateInitialized) {
        seedInitialQueue(initial);
        syncQueueState(initial);
      }
    } catch { }
  }
  return () => {
    unlistenQueueState();
    unlistenQueueItemProgress();
    unlistenFileCopied();
    unlistenHotkeyResult();
    unlistenHotkeyPermission();
    unlistenMediaPreview();
    unlistenCookieError();
    if (throttleTimer !== null) {
      clearTimeout(throttleTimer);
      throttleTimer = null;
    }
  };
}
