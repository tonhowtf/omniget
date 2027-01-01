<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { t, locale } from "$lib/i18n";
  import { visibleInterval } from "$lib/visibility";
  import { setToolbar, type ToolbarAction } from "$lib/stores/toolbar-store.svelte";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import {
    canRetryLocally,
    getDownloads,
    formatBytes,
    formatSpeed,
    formatEta,
    getFinishedCount,
    getSpeedHistory,
    syncQueueState,
    type GenericDownloadItem,
    type QueueKind,
    type StreamInfo,
  } from "$lib/stores/download-store.svelte";
  import { getDownloadStats } from "$lib/stores/download-stats.svelte";
  import PlatformIcon from "#components/icons/PlatformIcon.svelte";
  import QueueKindBadge from "#components/download/QueueKindBadge.svelte";
  import LoopMascot from "#components/mascot/LoopMascot.svelte";
  import { platformDisplayName } from "$lib/platform-display-names";
  import RootCauseHint from "#components/download/RootCauseHint.svelte";
  import DownloadSpeedGraph from "#components/download/DownloadSpeedGraph.svelte";
  import DownloadLog from "#components/download/DownloadLog.svelte";
  import DownloadPoster from "#components/download/DownloadPoster.svelte";
  import DownloadPhases from "#components/download/DownloadPhases.svelte";
  import DownloadCommand from "#components/download/DownloadCommand.svelte";
  import SegmentProgressBar from "#components/download/SegmentProgressBar.svelte";
  import DownloadDetailDrawer from "#components/download/DownloadDetailDrawer.svelte";
  import FailedLeftoversDialog, { type LeftoverFile } from "#components/download/FailedLeftoversDialog.svelte";
  import { confirm as confirmDialog, open as openFileDialog, save as saveFileDialog } from "@tauri-apps/plugin-dialog";
  import { translateBackendError } from "$lib/error-translate";
  import ReencodeDialog from "#components/dialog/ReencodeDialog.svelte";
  import VideoOpsOverlay from "#components/download/VideoOpsOverlay.svelte";
  import DownloadTools from "#components/download/tools/DownloadTools.svelte";
  import { page } from "$app/state";
  import { getSettings, updateSettings } from "$lib/stores/settings-store.svelte";
  import timeAgo from "$lib/time-ago";

  const VIDEO_EXTENSIONS = new Set([
    "mp4", "mkv", "webm", "mov", "avi", "ts", "m4v", "flv", "wmv", "mpg", "mpeg", "3gp", "ogv", "m2ts", "mts",
  ]);

  function fileExtension(path: string): string | null {
    const name = path.replace(/\\/g, "/").split("/").pop() ?? "";
    const dot = name.lastIndexOf(".");
    if (dot <= 0 || dot === name.length - 1) return null;
    return name.slice(dot + 1).toLowerCase();
  }

  function isVideoItem(item: GenericDownloadItem): boolean {
    if (item.filePath && (item.fileCount ?? 1) <= 1) {
      const ext = fileExtension(item.filePath);
      if (ext) return VIDEO_EXTENSIONS.has(ext);
    }
    if (item.downloadMode === "video") return true;
    return item.queueKind === "video";
  }

  function qualityChip(item: GenericDownloadItem): string | null {
    if (item.downloadMode === "audio") return $t('omnibox.quality_audio') as string;
    if (!item.quality) return null;
    const q = item.quality.toLowerCase();
    if (q === "audio") return $t('omnibox.quality_audio') as string;
    if (!isVideoItem(item)) return null;
    if (q === "best" || q === "highest") return $t('omnibox.quality_best_short') as string;
    return item.quality;
  }

  function platformLabel(platform: string, url?: string): string {
    if (!platform) return "";
    if (platform === "generic" || platform === "generic_ytdlp") return "Web";
    return platformDisplayName(platform, url);
  }

  function streamLabel(s: StreamInfo): string {
    const parts: string[] = [];
    const v = s.vcodec && s.vcodec !== "none" ? s.vcodec.split(".")[0] : null;
    const a = s.acodec && s.acodec !== "none" ? s.acodec.split(".")[0] : null;
    if (v && s.height) parts.push(`${s.height}p${s.fps && s.fps >= 48 ? Math.round(s.fps) : ""}`);
    else if (v) parts.push(s.format_note ?? s.format_id);
    else if (a) parts.push($t('omnibox.quality_audio') as string);
    if (s.ext) parts.push(s.ext);
    if (v) parts.push(v);
    else if (a) parts.push(a);
    return parts.join(" · ");
  }

  function formatChip(item: GenericDownloadItem): string | null {
    const all: StreamInfo[] = [...(item.streamsDone ?? []), ...(item.stream ? [item.stream] : [])];
    if (!all.length) return null;
    const video = all.find((s) => s.vcodec && s.vcodec !== "none");
    const audio = all.find((s) => s.acodec && s.acodec !== "none");
    if (video) {
      let label = streamLabel(video);
      if (audio && audio !== video) {
        const a = audio.acodec?.split(".")[0];
        if (a) label += ` + ${a}`;
      }
      return label;
    }
    return audio ? streamLabel(audio) : streamLabel(all[all.length - 1]);
  }

  function plannedSize(item: GenericDownloadItem): number | null {
    const all: StreamInfo[] = [...(item.streamsDone ?? []), ...(item.stream ? [item.stream] : [])];
    let sum = 0;
    for (const s of all) if (s.filesize) sum += s.filesize;
    return sum > 0 ? sum : null;
  }

  const NON_TRANSFER_PHASES = new Set([
    "preparing", "fetching_info", "starting", "connecting", "queued_starting", "checking_files",
    "waiting_rate_limit", "merging", "extracting_audio", "embedding_subtitles", "postprocessing",
  ]);

  function isTransferPhase(phase: string | undefined): boolean {
    return !phase || !NON_TRANSFER_PHASES.has(phase);
  }

  let clock = $state(Date.now());

  function elapsedLabel(item: GenericDownloadItem): string | null {
    if (!item.startedAtMs) return null;
    const s = Math.max(0, Math.floor((clock - item.startedAtMs) / 1000));
    if (s < 1) return null;
    const m = Math.floor(s / 60);
    const h = Math.floor(m / 60);
    const time = h > 0
      ? `${h}:${String(m % 60).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`
      : `${m}:${String(s % 60).padStart(2, "0")}`;
    return $t('downloads.detail.elapsed', { time }) as string;
  }

  let downloads = $derived(getDownloads());
  let genericList = $derived(
    [...downloads.values()].filter((d): d is GenericDownloadItem => d.kind === "generic")
  );

  type SortKey = "created" | "name" | "size" | "speed" | "progress";
  let searchQuery = $state("");
  let sortBy = $state<SortKey>("created");
  let selectedIds = $state(new Set<number>());
  let selectedRetryIds = $derived([...selectedIds].filter((id) => {
    const item = downloads.get(id);
    return item?.status === "error" && canRetryLocally(item.platform);
  }));
  let detailId = $state<number | null>(null);
  let detailItem = $derived(
    detailId !== null ? genericList.find((d) => d.id === detailId) ?? null : null
  );
  let afterAction = $state<"none" | "quit" | "sleep" | "restart" | "shutdown">("none");
  let customSpeedText = $state("");
  let currentLimit = $derived(getSettings()?.download.speed_limit?.trim() ?? "");

  const SPEED_PRESETS = new Set(["", "1M", "2M", "5M", "10M"]);

  function sortItems(list: GenericDownloadItem[]): GenericDownloadItem[] {
    if (sortBy === "created") return list;
    const copy = list.slice();
    copy.sort((a, b) => {
      if (sortBy === "name") return a.name.localeCompare(b.name);
      if (sortBy === "size") return (b.totalBytes ?? b.downloadedBytes) - (a.totalBytes ?? a.downloadedBytes);
      if (sortBy === "speed") return b.speed - a.speed;
      if (sortBy === "progress") return (b.percent ?? -1) - (a.percent ?? -1);
      return 0;
    });
    return copy;
  }

  let filteredGenericList = $derived.by(() => {
    const q = searchQuery.trim().toLowerCase();
    const matched = q
      ? genericList.filter((d) =>
          d.name.toLowerCase().includes(q)
          || d.platform.toLowerCase().includes(q)
          || (d.url?.toLowerCase().includes(q) ?? false)
        )
      : genericList;
    return sortItems(matched);
  });

  let grouped = $derived.by(() => {
    const active: GenericDownloadItem[] = [];
    const paused: GenericDownloadItem[] = [];
    const queued: GenericDownloadItem[] = [];
    const finished: GenericDownloadItem[] = [];
    const errored: GenericDownloadItem[] = [];
    const completed: GenericDownloadItem[] = [];
    for (const d of filteredGenericList) {
      if (d.status === "downloading" || d.status === "seeding") active.push(d);
      else if (d.status === "paused") paused.push(d);
      else if (d.status === "queued") queued.push(d);
      else {
        finished.push(d);
        if (d.status === "error") errored.push(d);
        else if (d.status === "complete") completed.push(d);
      }
    }
    return { active, paused, queued, finished, errored, completed };
  });
  let retryable = $derived(grouped.errored.filter((item) => canRetryLocally(item.platform)));

  function toggleSelected(id: number) {
    const next = new Set(selectedIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selectedIds = next;
  }

  function selectAllVisible() {
    selectedIds = new Set(filteredGenericList.map((d) => d.id));
  }

  function clearSelection() {
    selectedIds = new Set();
  }

  async function bulkAction(action: "pause" | "resume" | "retry" | "remove") {
    const ids = action === "retry" ? selectedRetryIds : [...selectedIds];
    for (const id of ids) {
      if (action === "pause") await pauseDownload(id);
      else if (action === "resume") await resumeDownload(id);
      else if (action === "retry") await retryDownload(id);
      else if (action === "remove") await finishRemove(id, false);
    }
    if (action === "remove") clearSelection();
  }

  async function refreshAfterDownloads() {
    try {
      const res = await invoke<{ action: "quit" | "sleep" | "restart" | "shutdown" | null }>("after_downloads_get");
      afterAction = res.action ?? "none";
    } catch {}
  }

  async function changeAfterDownloads(value: string) {
    const next = value as "none" | "quit" | "sleep" | "restart" | "shutdown";
    try {
      const res = await invoke<{ action: "quit" | "sleep" | "restart" | "shutdown" | null }>(
        "after_downloads_set",
        { action: next === "none" ? null : next },
      );
      afterAction = res.action ?? "none";
      if (next !== "none") showToast("success", $t(`downloads.tools.after_downloads.armed_${next}`) as string);
    } catch {
      showToast("error", $t("common.error") as string);
    }
  }

  function applyCustomSpeed() {
    const cleaned = customSpeedText.trim().toUpperCase();
    if (!cleaned || cleaned === "0") {
      customSpeedText = "";
      void updateSettings({ download: { speed_limit: "" } });
      return;
    }
    if (/^\d+(?:\.\d+)?[KM]?$/.test(cleaned)) {
      const val = /[KM]$/.test(cleaned) ? cleaned : `${cleaned}M`;
      customSpeedText = val;
      void updateSettings({ download: { speed_limit: val } });
    }
  }

  type StatusFilter = "all" | "active" | "queued" | "completed" | "failed";
  let statusFilter = $state<StatusFilter>("all");

  let filterCounts = $derived({
    all: genericList.length,
    active: grouped.active.length + grouped.paused.length,
    queued: grouped.queued.length,
    completed: grouped.completed.length,
    failed: grouped.errored.length,
  });

  let showSection = $derived({
    active: statusFilter === "all" || statusFilter === "active",
    queued: statusFilter === "all" || statusFilter === "queued",
    completed: statusFilter === "all" || statusFilter === "completed",
    failed: statusFilter === "all" || statusFilter === "failed",
  });

  const FINISHED_PAGE_SIZE = 20;
  const QUEUED_PAGE_SIZE = 40;
  let finishedVisibleCount = $state(FINISHED_PAGE_SIZE);
  let queuedVisibleCount = $state(QUEUED_PAGE_SIZE);
  let sequentialIds = $state<Set<number>>(new Set());
  let itemSpeedLimits = $state<Record<number, number>>({});

  let visibleQueued = $derived(
    grouped.queued.length <= queuedVisibleCount
      ? grouped.queued
      : grouped.queued.slice(0, queuedVisibleCount)
  );

  let visibleCompleted = $derived(
    grouped.completed.length <= finishedVisibleCount
      ? grouped.completed
      : grouped.completed.slice(0, finishedVisibleCount)
  );

  let hasLiveWork = $derived(grouped.active.length > 0 || grouped.queued.length > 0);
  let allDoneCelebration = $derived(
    statusFilter === "all" &&
    !searchQuery.trim() &&
    grouped.active.length === 0 &&
    grouped.paused.length === 0 &&
    grouped.queued.length === 0 &&
    grouped.errored.length === 0 &&
    grouped.completed.length > 0
  );
  let filteredVisibleEmpty = $derived(
    genericList.length > 0 &&
    (
      (showSection.active ? grouped.active.length + grouped.paused.length : 0) +
      (showSection.queued ? grouped.queued.length : 0) +
      (showSection.failed ? grouped.errored.length : 0) +
      (showSection.completed ? grouped.completed.length : 0)
    ) === 0
  );

  async function toggleSequentialPreview(id: number) {
    const next = !sequentialIds.has(id);
    try {
      await invoke("download_set_sequential", { id, sequential: next });
      const copy = new Set(sequentialIds);
      if (next) copy.add(id);
      else copy.delete(id);
      sequentialIds = copy;
      if (next) showToast("info", $t("downloads.preview_sequential_on") as string);
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e?.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  async function stopAndKeepStream(id: number) {
    try {
      await invoke("download_keep_stream", { id });
      showToast("info", $t("downloads.stop_and_keep") as string);
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e?.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  async function cycleItemSpeedLimit(id: number) {
    const current = itemSpeedLimits[id] ?? 0;
    const steps = [0, 1_048_576, 5_242_880];
    const next = steps[(steps.indexOf(current) + 1) % steps.length];
    try {
      await invoke("download_set_speed_limit", { id, bytesPerSec: next > 0 ? next : null });
      itemSpeedLimits = { ...itemSpeedLimits, [id]: next };
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e?.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  let hasDownloads = $derived(genericList.length > 0);
  let finishedCount = $derived(getFinishedCount());
  let dlStats = $derived(getDownloadStats());

  async function cancelGenericDownload(id: number) {
    try {
      await invoke("cancel_generic_download", { downloadId: id });
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  async function pauseDownload(id: number) {
    try {
      await invoke("pause_download", { downloadId: id });
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  async function resumeDownload(id: number) {
    try {
      await invoke("resume_download", { downloadId: id });
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  async function retryDownload(id: number) {
    try {
      await invoke("retry_download", { downloadId: id });
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg.startsWith("LINK_EXPIRED") ? ($t("downloads.history_link_expired") as string) : translateBackendError(msg, $t, $t));
    }
  }

  let pendingRemove = $state<number | null>(null);
  let pendingRemoveTimer = $state<ReturnType<typeof setTimeout> | null>(null);

  function removeItem(id: number) {
    if (pendingRemove === id) {
      if (pendingRemoveTimer) clearTimeout(pendingRemoveTimer);
      pendingRemove = null;
      pendingRemoveTimer = null;
      void removeOfferingLeftovers(id);
    } else {
      if (pendingRemoveTimer) clearTimeout(pendingRemoveTimer);
      pendingRemove = id;
      pendingRemoveTimer = setTimeout(() => {
        pendingRemove = null;
        pendingRemoveTimer = null;
      }, 3000);
    }
  }

  let leftoversOpen = $state(false);
  let leftoverFiles = $state<LeftoverFile[]>([]);
  let leftoversId = $state<number | null>(null);

  async function removeOfferingLeftovers(id: number) {
    let files: LeftoverFile[] = [];
    try {
      files = await invoke<LeftoverFile[]>("failed_download_leftovers", { downloadId: id });
    } catch {
      files = [];
    }
    if (files.length > 0) {
      leftoverFiles = files;
      leftoversId = id;
      leftoversOpen = true;
      return;
    }
    await finishRemove(id, false);
  }

  async function finishRemove(id: number, deletePartials: boolean) {
    try {
      await invoke("remove_download", { downloadId: id, deletePartials });
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  let importedArchiveCount = $state(0);

  async function refreshImportedArchiveCount() {
    try {
      importedArchiveCount = await invoke<number>("imported_archive_count");
    } catch {
      importedArchiveCount = 0;
    }
  }

  async function importArchive() {
    const path = await openFileDialog({
      title: $t("downloads.archive_import_title") as string,
      filters: [{ name: "yt-dlp archive", extensions: ["txt"] }],
      multiple: false,
    });
    if (!path || typeof path !== "string") return;
    try {
      const report = await invoke<{ read: number; added: number }>("import_ytdlp_archive", { path });
      showToast("success", $t("downloads.archive_imported", { added: report.added, read: report.read }) as string);
      await refreshImportedArchiveCount();
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? "";
      showToast("error", translateBackendError(msg, $t, $t));
    }
  }

  async function exportArchive() {
    const path = await saveFileDialog({
      title: $t("downloads.archive_export_title") as string,
      defaultPath: "archive.txt",
      filters: [{ name: "yt-dlp archive", extensions: ["txt"] }],
    });
    if (!path) return;
    try {
      const report = await invoke<{ written: number; skipped: number }>("export_ytdlp_archive", { path });
      showToast("success", $t("downloads.archive_exported", { written: report.written, skipped: report.skipped }) as string);
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? "";
      showToast("error", translateBackendError(msg, $t, $t));
    }
  }

  async function removeItemWithFile(id: number) {
    if (!(await confirmDialog($t("downloads.delete_file_confirm") as string, {
      title: $t("downloads.delete_file") as string,
      kind: "warning",
      okLabel: $t("downloads.delete_file") as string,
      cancelLabel: $t("common.cancel") as string,
    }))) return;
    try {
      await invoke("remove_download", { downloadId: id, deleteFile: true });
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  async function clearFinished() {
    if (!(await confirmDialog($t("downloads.clear_confirm") as string, {
      title: $t("downloads.clear_finished") as string,
      kind: "warning",
      okLabel: $t("downloads.clear_finished") as string,
      cancelLabel: $t("common.cancel") as string,
    }))) return;
    try {
      await invoke("clear_finished_downloads");
      clearSelection();
      showToast("success", $t("downloads.clear_finished_done") as string);
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  async function clearAllQueue() {
    if (!(await confirmDialog($t("downloads.clear_all_confirm", { count: genericList.length }) as string, {
      title: $t("downloads.clear_all") as string,
      kind: "warning",
      okLabel: $t("downloads.clear_all") as string,
      cancelLabel: $t("common.cancel") as string,
    }))) return;
    try {
      const removed = await invoke<number>("clear_all_downloads");
      syncQueueState([]);
      clearSelection();
      detailId = null;
      pendingRemove = null;
      if (pendingRemoveTimer) {
        clearTimeout(pendingRemoveTimer);
        pendingRemoveTimer = null;
      }
      showToast("success", $t("downloads.clear_all_done", { count: removed }) as string, {
        title: $t("downloads.clear_all") as string,
      });
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  async function pauseAll() {
    try {
      await invoke("pause_all_downloads");
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  async function resumeAll() {
    try {
      await invoke("resume_all_downloads");
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  async function revealFile(path: string) {
    try {
      await invoke("reveal_file", { path });
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  function dblClickOpen(node: HTMLElement, path: string | null) {
    let currentPath = path;
    const handler = () => {
      if (currentPath) void openFile(currentPath);
    };
    node.addEventListener("dblclick", handler);
    return {
      update(nextPath: string | null) {
        currentPath = nextPath;
      },
      destroy() {
        node.removeEventListener("dblclick", handler);
      },
    };
  }

  async function openFile(path: string) {
    try {
      await invoke("open_path_default", { path });
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  let reencodePath = $state<string | null>(null);

  function openReencode(path: string) {
    reencodePath = path;
  }

  let videoOps = $state<{ id: number; filePath: string } | null>(null);

  $effect(() => {
    if (detailId !== null && !detailItem) detailId = null;
    const selected = videoOps;
    if (selected && !genericList.some((item) => item.id === selected.id && item.filePath === selected.filePath)) {
      videoOps = null;
    }
  });

  type HistoryEntry = {
    id: number;
    url: string;
    platform: string;
    title: string;
    file_path: string | null;
    file_size_bytes: number | null;
    total_bytes: number | null;
    success: boolean;
    error: string | null;
    completed_at: number;
    thumbnail_url: string | null;
    kind: QueueKind | null;
  };

  const initialTool = page.url.searchParams.get("tool");
  let viewMode = $state<"active" | "history" | "tools">(
    page.url.searchParams.get("view") === "tools" || initialTool ? "tools" : "active",
  );

  $effect(() => {
    const actions: ToolbarAction[] = [];
    if (viewMode === "active") {
      if (grouped.active.length > 0) {
        actions.push({ id: "pause-all", label: $t("downloads.pause_all") as string, icon: "M8 5v14M16 5v14", onClick: pauseAll });
      }
      if (grouped.paused.length > 0) {
        actions.push({ id: "resume-all", label: $t("downloads.resume_all") as string, icon: "M7 4l13 8-13 8z", onClick: resumeAll });
      }
      if (retryable.length > 0) {
        actions.push({
          id: "retry-failed",
          label: `${$t("downloads.retry")} (${retryable.length})`,
          icon: "M1 4v6h6M23 20v-6h-6M20.49 9A9 9 0 0 0 5.64 5.64L1 10m22 4-4.64 4.36A9 9 0 0 1 3.51 15",
          onClick: async () => {
            for (const failed of retryable) {
              await retryDownload(failed.id);
            }
          },
        });
      }
      if (finishedCount > 0 && genericList.length > finishedCount) {
        actions.push({ id: "clear-finished", label: $t("downloads.clear_finished") as string, icon: "M3 6h18M8 6V4h8v2M6 6l1 14h10l1-14M10 11l2 2 4-4", onClick: clearFinished });
      }
      if (genericList.length > 0) {
        actions.push({ id: "clear-all", label: $t("downloads.clear_all") as string, showLabel: true, icon: "M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3", onClick: clearAllQueue });
      }
    } else if (viewMode === "history") {
      actions.push({ id: "import-archive", label: $t("downloads.archive_import") as string, icon: "M12 3v12M7 10l5 5 5-5M4 21h16", onClick: importArchive });
      actions.push({ id: "export-archive", label: $t("downloads.archive_export") as string, icon: "M12 15V3M7 8l5-5 5 5M4 21h16", onClick: exportArchive });
    }
    if (viewMode === "history" && historyEntries.length > 0) {
      actions.push({ id: "clear-history", label: $t("downloads.history_clear") as string, icon: "M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3", onClick: clearHistory });
    }
    return setToolbar({
      segments: [
        { id: "active", label: $t("downloads.view_queue") as string, count: filterCounts.active },
        { id: "history", label: $t("downloads.view_history") as string },
        { id: "tools", label: $t("downloads.view_tools") as string },
      ],
      activeSegment: viewMode,
      onSegment: (id) => {
        if (id === "history") { if (viewMode !== "history") toggleHistoryView(); }
        else if (id === "tools") viewMode = "tools";
        else viewMode = "active";
      },
      actions,
    });
  });
  let historyEntries = $state<HistoryEntry[]>([]);
  const HISTORY_PAGE_SIZE = 50;
  const HISTORY_MAX = 10_000;
  let historyVisibleCount = $state(HISTORY_PAGE_SIZE);
  let visibleHistory = $derived(
    historyEntries.length <= historyVisibleCount
      ? historyEntries
      : historyEntries.slice(0, historyVisibleCount)
  );
  let historyLoading = $state(false);

  async function openFileFolder(filePath: string) {
    try {
      await invoke("reveal_file", { path: filePath });
    } catch {
      try {
        await invoke("open_path_default", { path: filePath });
      } catch {}
    }
  }

  async function loadHistory() {
    historyLoading = true;
    historyVisibleCount = HISTORY_PAGE_SIZE;
    void refreshImportedArchiveCount();
    try {
      historyEntries = await invoke<HistoryEntry[]>("get_download_history");
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    } finally {
      historyLoading = false;
    }
  }

  async function clearHistory() {
    if (!(await confirmDialog($t("downloads.history_clear_confirm") as string, {
      title: $t("downloads.history_clear") as string,
      kind: "warning",
      okLabel: $t("downloads.history_clear") as string,
      cancelLabel: $t("common.cancel") as string,
    }))) return;
    try {
      await invoke("clear_download_history");
      historyEntries = [];
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  function toggleHistoryView() {
    if (viewMode === "history") {
      viewMode = "active";
    } else {
      viewMode = "history";
      loadHistory();
    }
  }

  async function historyRetry(url: string, platform: string) {
    if (url.includes("[REDACTED]")) {
      showToast("error", $t("downloads.history_link_expired") as string);
      return;
    }
    try {
      const settings = (await import("$lib/stores/settings-store.svelte")).getSettings();
      const outputDir = settings?.download.default_output_dir ?? "";
      if (!outputDir) {
        showToast("error", $t("common.error") as string);
        return;
      }
      await invoke("download_from_url", {
        url,
        outputDir,
        downloadMode: null,
        quality: settings?.download.video_quality ?? "best",
        formatId: null,
        referer: null,
      });
      viewMode = "active";
      showToast("info", $t("downloads.history_requeued") as string);
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  let dragId = $state<number | null>(null);
  let dropTargetId = $state<number | null>(null);
  let dropPosition = $state<"before" | "after">("before");

  function onDragStart(e: DragEvent, id: number) {
    dragId = id;
    if (e.dataTransfer) {
      e.dataTransfer.effectAllowed = "move";
      e.dataTransfer.setData("text/plain", String(id));
    }
  }

  function onDragOver(e: DragEvent, id: number) {
    if (dragId === null || dragId === id) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
    const target = e.currentTarget as HTMLElement;
    const rect = target.getBoundingClientRect();
    const midpoint = rect.top + rect.height / 2;
    dropPosition = e.clientY < midpoint ? "before" : "after";
    dropTargetId = id;
  }

  function onDragLeave(e: DragEvent, id: number) {
    if (dropTargetId === id) {
      dropTargetId = null;
    }
  }

  function onDrop(e: DragEvent, targetId: number) {
    e.preventDefault();
    const movingId = dragId;
    const position = dropPosition;
    dragId = null;
    dropTargetId = null;
    if (movingId === null || movingId === targetId) return;
    void moveQueued(movingId, targetId, position);
  }

  async function moveQueued(movingId: number, targetId: number | undefined, position: "before" | "after") {
    if (targetId === undefined) return;
    const order = grouped.queued.map((q) => q.id);
    const fromIdx = order.indexOf(movingId);
    if (fromIdx === -1) return;
    order.splice(fromIdx, 1);
    let targetIdx = order.indexOf(targetId);
    if (targetIdx === -1) return;
    if (position === "after") targetIdx += 1;
    order.splice(targetIdx, 0, movingId);

    try {
      await invoke<boolean>("reorder_queue", { ids: order });
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("common.error");
      showToast("error", msg);
    }
  }

  function onDragEnd() {
    dragId = null;
    dropTargetId = null;
  }

  function onKeydown(e: KeyboardEvent) {
    if (detailId !== null || videoOps) return;
    const target = e.target as HTMLElement | null;
    const tag = target?.tagName?.toLowerCase();
    const isEditable =
      tag === "input" ||
      tag === "textarea" ||
      tag === "select" ||
      target?.isContentEditable;
    if (isEditable) return;
    if (e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey && (e.key === "h" || e.key === "H")) {
      e.preventDefault();
      toggleHistoryView();
    }
  }

  $effect(() => {
    if (selectedIds.size === 0) return;
    const valid = new Set(genericList.map((d) => d.id));
    let changed = false;
    for (const id of selectedIds) {
      if (!valid.has(id)) {
        changed = true;
        break;
      }
    }
    if (changed) {
      selectedIds = new Set([...selectedIds].filter((id) => valid.has(id)));
    }
  });

  $effect(() => {
    // WHY: Only tick the elapsed-time clock while downloads are actually running or queued.
    if (!hasLiveWork) return;
    clock = Date.now();
    return visibleInterval(() => { clock = Date.now(); }, 1000, { runOnVisible: true });
  });

  onMount(() => {
    window.addEventListener("keydown", onKeydown);
    void refreshAfterDownloads();
    const savedLimit = getSettings()?.download.speed_limit?.trim() ?? "";
    if (savedLimit && !SPEED_PRESETS.has(savedLimit)) {
      customSpeedText = savedLimit;
    }
    return () => {
      window.removeEventListener("keydown", onKeydown);
      if (pendingRemoveTimer) {
        clearTimeout(pendingRemoveTimer);
        pendingRemoveTimer = null;
      }
    };
  });

</script>

{#if hasDownloads || viewMode !== "active"}
  <div class="downloads-page downloads-mac" data-agent-readiness={historyLoading ? "loading" : "ready"}>
    {#if viewMode === "active"}
    <div class="downloads-header">
      {#if dlStats.totalDownloads > 0}
        <span class="downloads-stats">{$t(dlStats.totalDownloads === 1 ? 'downloads.stats_line_one' : 'downloads.stats_line', { count: String(dlStats.totalDownloads), size: formatBytes(dlStats.totalBytes) })}</span>
      {/if}
      <div class="bulk-actions">
        <label class="speed-limit-field">
          <span class="speed-limit-label">{$t('downloads.tools.after_downloads.title')}</span>
          <select
            class="speed-limit-selector"
            value={afterAction}
            onchange={(e) => changeAfterDownloads(e.currentTarget.value)}
          >
            <option value="none">{$t('downloads.tools.after_downloads.action_none')}</option>
            <option value="quit">{$t('downloads.tools.after_downloads.action_quit')}</option>
            <option value="sleep">{$t('downloads.tools.after_downloads.action_sleep')}</option>
            <option value="restart">{$t('downloads.tools.after_downloads.action_restart')}</option>
            <option value="shutdown">{$t('downloads.tools.after_downloads.action_shutdown')}</option>
          </select>
        </label>
        <label class="speed-limit-field">
          <span class="speed-limit-label">{$t('settings.download.speed_limit')}</span>
          <select
            class="speed-limit-selector"
            value={SPEED_PRESETS.has(currentLimit) ? (currentLimit || "unlimited") : "custom"}
            onchange={(e) => {
              const val = e.currentTarget.value;
              if (val === "custom") {
                if (!customSpeedText) customSpeedText = "3M";
                applyCustomSpeed();
              } else {
                customSpeedText = "";
                updateSettings({ download: { speed_limit: val === "unlimited" ? "" : val } });
              }
            }}
          >
            <option value="unlimited">{$t('downloads.speed_unlimited')}</option>
            <option value="1M">1 MB/s</option>
            <option value="2M">2 MB/s</option>
            <option value="5M">5 MB/s</option>
            <option value="10M">10 MB/s</option>
            <option value="custom">{$t('downloads.speed_custom')}</option>
          </select>
          {#if !SPEED_PRESETS.has(currentLimit) || customSpeedText}
            <input
              type="text"
              class="custom-speed-input"
              dir="ltr"
              spellcheck="false"
              placeholder="2.5M"
              bind:value={customSpeedText}
              onchange={applyCustomSpeed}
              aria-label={$t('downloads.speed_custom') as string}
            />
          {/if}
        </label>
      </div>
    </div>
    <div class="queue-controls">
      <input
        type="search"
        class="queue-search"
        bind:value={searchQuery}
        placeholder={$t('downloads.search_placeholder') as string}
        aria-label={$t('downloads.search_placeholder') as string}
      />
      <select class="speed-limit-selector" bind:value={sortBy} aria-label={$t('downloads.sort_label') as string}>
        <option value="created">{$t('downloads.sort_created')}</option>
        <option value="name">{$t('downloads.sort_name')}</option>
        <option value="size">{$t('downloads.sort_size')}</option>
        <option value="speed">{$t('downloads.sort_speed')}</option>
        <option value="progress">{$t('downloads.sort_progress')}</option>
      </select>
    </div>
    {#if selectedIds.size > 0}
      <div class="selection-bar" role="region" aria-label={$t('downloads.bulk_selected', { count: selectedIds.size }) as string}>
        <span>{$t('downloads.bulk_selected', { count: selectedIds.size })}</span>
        <div class="selection-btns">
          <button type="button" class="btn btn-secondary btn-sm" onclick={selectAllVisible}>{$t('omnibox.playlist_all')}</button>
          <button type="button" class="btn btn-secondary btn-sm" onclick={() => bulkAction("pause")}>{$t('downloads.pause')}</button>
          <button type="button" class="btn btn-secondary btn-sm" onclick={() => bulkAction("resume")}>{$t('downloads.resume')}</button>
          {#if selectedRetryIds.length}
            <button type="button" class="btn btn-secondary btn-sm" onclick={() => bulkAction("retry")}>{$t('downloads.retry')}</button>
          {/if}
          <button type="button" class="btn btn-secondary btn-sm" onclick={() => bulkAction("remove")}>{$t('settings.rebrand.downloads.remove')}</button>
          <button type="button" class="btn btn-secondary btn-sm" onclick={clearSelection}>{$t('omnibox.playlist_none')}</button>
        </div>
      </div>
    {/if}
    {/if}

    {#if viewMode === "active"}
    <div class="filter-pills segmented" role="group" aria-label={$t('downloads.filter_label')}>
      {#each [
        { value: 'all', labelKey: 'downloads.filter.all', count: filterCounts.all },
        { value: 'active', labelKey: 'downloads.filter.active', count: filterCounts.active },
        { value: 'queued', labelKey: 'downloads.filter.queued', count: filterCounts.queued },
        { value: 'completed', labelKey: 'downloads.filter.completed', count: filterCounts.completed },
        { value: 'failed', labelKey: 'downloads.filter.failed', count: filterCounts.failed },
      ] as pill}
        <button
          type="button"
          class="filter-pill segmented-btn"
          class:active={statusFilter === pill.value}
          aria-pressed={statusFilter === pill.value}
          onclick={() => { statusFilter = pill.value as StatusFilter; finishedVisibleCount = FINISHED_PAGE_SIZE; }}
        >
          <span>{$t(pill.labelKey)}</span>
          <span class="filter-count">{pill.count}</span>
        </button>
      {/each}
    </div>

    <div class="download-list">
      {#if allDoneCelebration}
        <div class="downloads-done-banner" role="status">
          <LoopMascot variant="complete" size={44} celebrate />
          <div class="downloads-done-copy">
            <strong>{$t('downloads.all_done_title')}</strong>
            <span>{$t('downloads.all_done_hint')}</span>
          </div>
        </div>
      {/if}

      {#if filteredVisibleEmpty}
        <div class="downloads-filtered-empty" role="status">
          <LoopMascot variant="stalled" size={76} />
          <p class="empty-hint">{$t('downloads.filtered_empty')}</p>
          <button type="button" class="btn btn-secondary btn-sm" onclick={() => { statusFilter = "all"; searchQuery = ""; }}>
            {$t('downloads.clear_filter')}
          </button>
        </div>
      {/if}

      {#if showSection.active}
        {#each grouped.active as item (item.id)}
          {@render genericItem(item)}
        {/each}

        {#each grouped.paused as item (item.id)}
          {@render genericItem(item)}
        {/each}

      {/if}

      {#if showSection.queued && grouped.queued.length > 0}
        <h5 class="section-label">
          {$t('downloads.section_queued')}
          {#if grouped.queued.length > 1}
            <span class="queue-reorder-hint">{$t('downloads.reorder_hint')}</span>
          {/if}
        </h5>
        {#each visibleQueued as item, index (item.id)}
          <div
            class="queue-drop-zone"
            class:drop-before={dropTargetId === item.id && dropPosition === "before"}
            class:drop-after={dropTargetId === item.id && dropPosition === "after"}
            class:dragging={dragId === item.id}
            draggable="true"
            role="listitem"
            ondragstart={(e) => onDragStart(e, item.id)}
            ondragover={(e) => onDragOver(e, item.id)}
            ondragleave={(e) => onDragLeave(e, item.id)}
            ondrop={(e) => onDrop(e, item.id)}
            ondragend={onDragEnd}
          >
            {@render genericItem(item, index)}
          </div>
        {/each}
        {#if grouped.queued.length > queuedVisibleCount}
          <button
            class="button show-more-btn"
            onclick={() => { queuedVisibleCount += QUEUED_PAGE_SIZE; }}
          >
            {$t('downloads.show_more', { count: grouped.queued.length - queuedVisibleCount })}
          </button>
        {/if}
      {/if}

      {#if showSection.failed && grouped.errored.length > 0}
        <h5 class="section-label">
          {$t('downloads.section_failed')}
        </h5>
        {#each grouped.errored as item (item.id)}
          {@render genericItem(item)}
        {/each}
      {/if}

      {#if showSection.completed && grouped.completed.length > 0}
        <h5 class="section-label">
          {$t('downloads.section_finished')}
        </h5>
        {#each visibleCompleted as item (item.id)}
          {@render genericItem(item)}
        {/each}
        {#if grouped.completed.length > finishedVisibleCount}
          <button
            class="button show-more-btn"
            onclick={() => { finishedVisibleCount += FINISHED_PAGE_SIZE; }}
          >
            {$t('downloads.show_more', { count: grouped.completed.length - finishedVisibleCount })}
          </button>
        {/if}
      {/if}
    </div>
    {:else if viewMode === "history"}
      <div class="history-view">
        {#if importedArchiveCount > 0}
          <p class="history-archive-count">{$t("downloads.archive_count", { count: importedArchiveCount })}</p>
        {/if}
        {#if historyLoading}
          <p class="history-empty">{$t('downloads.history_loading')}</p>
        {:else if historyEntries.length === 0}
          <div class="history-empty-state">
            <LoopMascot variant="idle" size={72} />
            <p class="history-empty-text">{$t('downloads.history_empty')}</p>
          </div>
        {:else}
          <p class="history-archive-count">
            {$t("downloads.history_summary", { total: historyEntries.length.toLocaleString(), limit: HISTORY_MAX.toLocaleString() })}
          </p>
          <ul class="history-list">
            {#each visibleHistory as entry (entry.id)}
              <li class="history-item" data-success={entry.success}>
                <div class="history-item-head">
                  {#if entry.thumbnail_url}
                    <img
                      src={entry.thumbnail_url}
                      alt=""
                      class="queue-thumb"
                      loading="lazy"
                      onerror={(e) => { (e.target as HTMLImageElement).style.display = 'none'; }}
                    />
                  {/if}
                  <PlatformIcon platform={entry.platform} size={16} />
                  {#if entry.kind}
                    <QueueKindBadge kind={entry.kind} size={14} />
                  {/if}
                  <span class="history-title" dir={entry.title ? "auto" : "ltr"}>{entry.title || entry.url}</span>
                  <span class="history-time">{timeAgo(entry.completed_at * 1000, $locale)}</span>
                </div>
                <div class="history-item-meta">
                  {#if entry.success && entry.file_size_bytes}
                    <span class="history-meta-chip" dir="ltr">{formatBytes(entry.file_size_bytes)}</span>
                  {/if}
                  {#if !entry.success && entry.error}
                    <span class="history-meta-chip history-meta-error">{translateBackendError(entry.error, $t, $t)}</span>
                  {/if}
                </div>
                <div class="history-item-actions">
                  {#if entry.success && entry.file_path}
                    <button
                      class="action-icon-btn reveal-action"
                      onclick={() => revealFile(entry.file_path!)}
                      aria-label={$t('downloads.open_folder')}
                      title={$t('downloads.open_folder')}
                    >
                      <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M22 19a2 2 0 01-2 2H4a2 2 0 01-2-2V5a2 2 0 012-2h5l2 3h9a2 2 0 012 2z" />
                      </svg>
                    <span>{$t('downloads.open_folder')}</span>
</button>
                  {/if}
                  {#if entry.success && entry.file_path && entry.kind === "video"}
                    <button
                      class="action-icon-btn"
                      onclick={() => openReencode(entry.file_path!)}
                      aria-label={$t('reencode.action_label')}
                      title={$t('reencode.action_label')}
                    >
                      <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                        <polyline points="4 14 10 14 10 20" />
                        <polyline points="20 10 14 10 14 4" />
                        <line x1="14" y1="10" x2="21" y2="3" />
                        <line x1="3" y1="21" x2="10" y2="14" />
                      </svg>
                    </button>
                  {/if}
                  <button
                    class="action-icon-btn"
                    onclick={() => historyRetry(entry.url, entry.platform)}
                    aria-label={$t('downloads.history_redownload')}
                    title={$t('downloads.history_redownload')}
                  >
                    <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                      <polyline points="23 4 23 10 17 10" />
                      <path d="M20.49 15a9 9 0 11-2.12-9.36L23 10" />
                    </svg>
                  </button>
                </div>
              </li>
            {/each}
          </ul>
          {#if historyEntries.length > historyVisibleCount}
            <button
              class="button show-more-btn"
              onclick={() => { historyVisibleCount += HISTORY_PAGE_SIZE; }}
            >
              {$t('downloads.show_more', { count: historyEntries.length - historyVisibleCount })}
            </button>
          {/if}
        {/if}
      </div>
    {:else if viewMode === "tools"}
      <DownloadTools {initialTool} />
    {/if}
  </div>
{:else}
  <div class="downloads-empty downloads-mac-empty">
    <LoopMascot variant="idle" size={104} />
    <div class="empty-copy">
      <p class="empty-text">{$t('downloads.empty')}</p>
      <p class="empty-hint">{$t('downloads.empty_hint')}</p>
    </div>
    <a href="/" class="btn btn-primary btn-lg">{$t('downloads.empty_cta')}</a>
    {#if dlStats.totalDownloads > 0}
      <p class="empty-value">{$t(dlStats.totalDownloads === 1 ? 'downloads.stats_line_one' : 'downloads.stats_line', { count: String(dlStats.totalDownloads), size: formatBytes(dlStats.totalBytes) })}</p>
    {/if}
  </div>
{/if}

<ReencodeDialog bind:inputPath={reencodePath} />

{#if videoOps}
  <VideoOpsOverlay filePath={videoOps.filePath} onClose={() => (videoOps = null)} />
{/if}

{#snippet genericItem(item: GenericDownloadItem, queueIndex?: number)}
  {@const instagramFolder = item.platform === "instagram" && item.queueKind === "generic"}
  {@const titleId = `download-item-title-${item.id}`}
  {@const statusId = `download-item-status-${item.id}`}
  {@const description = `${titleId} ${statusId}`}
  <div class="download-item" data-status={item.status} data-phase={item.phase} use:dblClickOpen={item.status === "complete" ? (item.filePath ?? null) : null}>
    <div class="item-row">
      <input
        type="checkbox"
        class="item-select"
        checked={selectedIds.has(item.id)}
        onchange={() => toggleSelected(item.id)}
        aria-label={item.name}
        aria-describedby={statusId}
      />
      <DownloadPoster
        src={item.thumbnail_url}
        kind={item.queueKind}
        loading={item.status === "downloading" && (item.phase === "fetching_info" || item.phase === "preparing" || item.phase === "queued_starting")}
        durationSeconds={item.durationSeconds}
        size={item.status === "downloading" || item.status === "paused" || item.status === "seeding" ? "md" : "sm"}
      />
      <div class="item-body">
        <div class="item-header">
          <div class="item-header-left">
            <span class="item-name" dir="auto" id={titleId} title={item.name}>{item.name}</span>
          </div>
          <div class="item-header-actions">
            {#if item.status === "downloading"}
              {@const isSeq = sequentialIds.has(item.id)}
              {@const itemCap = itemSpeedLimits[item.id] ?? 0}
              {@const limitLabel = `${$t('downloads.speed_item_limit')}: ${itemCap === 0 ? $t('downloads.speed_unlimited') : formatSpeed(itemCap)}`}
              {#if isVideoItem(item) || item.downloadMode === "audio"}
                <button
                  type="button"
                  class="action-icon-btn"
                  class:mdm-toggle-on={isSeq}
                  aria-pressed={isSeq}
                  onclick={() => toggleSequentialPreview(item.id)}
                  aria-describedby={description}
                  aria-label={$t('downloads.preview_sequential')}
                  title={$t(isSeq ? 'downloads.preview_sequential_on' : 'downloads.preview_sequential')}
                >
                  <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <polygon points="6 4 20 12 6 20 6 4" />
                  </svg>
                </button>
              {/if}
              <button
                type="button"
                class="action-icon-btn"
                class:mdm-toggle-on={itemCap > 0}
                onclick={() => cycleItemSpeedLimit(item.id)}
                aria-describedby={description}
                aria-label={limitLabel}
                title={limitLabel}
              >
                <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M12 14l4-4" />
                  <path d="M3.34 19a10 10 0 1 1 17.32 0" />
                </svg>
              </button>
              {#if !item.totalBytes}
                <button
                  type="button"
                  class="action-icon-btn"
                  onclick={() => stopAndKeepStream(item.id)}
                  aria-describedby={description}
                  aria-label={$t('downloads.stop_and_keep')}
                  title={$t('downloads.stop_and_keep')}
                >
                  <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z" />
                    <polyline points="17 21 17 13 7 13 7 21" />
                  </svg>
                </button>
              {/if}
              <button
                class="action-icon-btn"
                onclick={() => pauseDownload(item.id)}
                aria-describedby={description}
                aria-label={$t('downloads.pause')}
              >
                <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <rect x="6" y="4" width="4" height="16" />
                  <rect x="14" y="4" width="4" height="16" />
                </svg>
              </button>
              <button
                class="action-icon-btn"
                onclick={() => cancelGenericDownload(item.id)}
                aria-describedby={description}
                aria-label={$t('downloads.cancel')}
              >
                <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M18 6L6 18M6 6l12 12" />
                </svg>
              </button>
            {:else if item.status === "seeding"}
              <button
                class="action-icon-btn"
                onclick={() => pauseDownload(item.id)}
                aria-describedby={description}
                aria-label={$t('downloads.pause_seeding')}
                title={$t('downloads.pause_seeding')}
              >
                <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <rect x="6" y="4" width="4" height="16" />
                  <rect x="14" y="4" width="4" height="16" />
                </svg>
              </button>
              {#if item.filePath}
                <button
                  class="action-icon-btn"
                  onclick={() => revealFile(item.filePath!)}
                  aria-describedby={description}
                  aria-label={$t('downloads.open_folder')}
                  title={$t('downloads.open_folder')}
                >
                  <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M22 19a2 2 0 01-2 2H4a2 2 0 01-2-2V5a2 2 0 012-2h5l2 3h9a2 2 0 012 2z" />
                  </svg>
                </button>
              {/if}
              <button
                class="action-icon-btn"
                onclick={() => removeItem(item.id)}
                aria-describedby={description}
                aria-label={$t('downloads.stop')}
                title={$t('downloads.stop')}
              >
                <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor">
                  <rect x="6" y="6" width="12" height="12" />
                </svg>
              </button>
            {:else if item.status === "paused"}
              <button
                class="action-icon-btn"
                onclick={() => resumeDownload(item.id)}
                aria-describedby={description}
                aria-label={$t('downloads.resume')}
              >
                <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <polygon points="5 3 19 12 5 21 5 3" />
                </svg>
              </button>
              <button
                class="action-icon-btn"
                onclick={() => cancelGenericDownload(item.id)}
                aria-describedby={description}
                aria-label={$t('downloads.cancel')}
              >
                <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M18 6L6 18M6 6l12 12" />
                </svg>
              </button>
            {:else if item.status === "error"}
              {#if canRetryLocally(item.platform)}
                <button
                  class="action-icon-btn"
                  onclick={() => retryDownload(item.id)}
                  aria-describedby={description}
                  aria-label={$t('downloads.retry')}
                >
                  <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <polyline points="23 4 23 10 17 10" />
                    <path d="M20.49 15a9 9 0 11-2.12-9.36L23 10" />
                  </svg>
                </button>
              {/if}
              <button
                class="action-icon-btn"
                class:confirm-remove={pendingRemove === item.id}
                onclick={() => removeItem(item.id)}
                aria-label={pendingRemove === item.id ? $t('downloads.confirm_remove') : $t('settings.rebrand.downloads.remove')}
                aria-describedby={description}
                title={pendingRemove === item.id ? $t('downloads.confirm_remove') : $t('settings.rebrand.downloads.remove')}
              >
                {#if pendingRemove === item.id}
                  <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M5 12l5 5L20 7" />
                  </svg>
                {:else}
                  <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M18 6L6 18M6 6l12 12" />
                  </svg>
                {/if}
              </button>
            {:else if item.status === "complete" && item.filePath}
              <button class="action-icon-btn reveal-action open-action" aria-describedby={description} onclick={() => openFile(item.filePath!)}>
                <span>{instagramFolder ? $t("global_dl.open_folder") : $t("downloads.open_file")}</span>
              </button>
              <button
                class="action-icon-btn reveal-action"
                onclick={() => revealFile(item.filePath!)}
                aria-describedby={description}
                aria-label={$t('downloads.open_folder')}
                title={$t('downloads.open_folder')}
              >
                <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M22 19a2 2 0 01-2 2H4a2 2 0 01-2-2V5a2 2 0 012-2h5l2 3h9a2 2 0 012 2z" />
                </svg>
              <span>{$t('downloads.open_folder')}</span>
</button>
              {#if item.queueKind === "video"}
                <button
                  class="action-icon-btn"
                  onclick={() => openReencode(item.filePath!)}
                  aria-describedby={description}
                  aria-label={$t('reencode.action_label')}
                  title={$t('reencode.action_label')}
                >
                  <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <polyline points="4 14 10 14 10 20" />
                    <polyline points="20 10 14 10 14 4" />
                    <line x1="14" y1="10" x2="21" y2="3" />
                    <line x1="3" y1="21" x2="10" y2="14" />
                  </svg>
                </button>
                <button
                  class="action-icon-btn"
                  id={`download-video-ops-${item.id}`}
                  aria-haspopup="dialog"
                  onclick={() => (videoOps = { id: item.id, filePath: item.filePath! })}
                  aria-describedby={description}
                  aria-label={$t('downloads.vop.action_label')}
                  title={$t('downloads.vop.action_label')}
                >
                  <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M12 2 2 7l10 5 10-5-10-5Z" />
                    <path d="m2 17 10 5 10-5M2 12l10 5 10-5" />
                  </svg>
                </button>
              {/if}
              {#if !instagramFolder}
                <button
                  class="action-icon-btn"
                  onclick={() => removeItemWithFile(item.id)}
                  aria-describedby={description}
                  aria-label={$t('downloads.delete_file')}
                  title={$t('downloads.delete_file')}
                >
                  <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <polyline points="3 6 5 6 21 6" />
                    <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
                    <line x1="10" y1="11" x2="10" y2="17" />
                    <line x1="14" y1="11" x2="14" y2="17" />
                  </svg>
                </button>
              {/if}
              <button
                class="action-icon-btn"
                class:confirm-remove={pendingRemove === item.id}
                onclick={() => removeItem(item.id)}
                aria-label={pendingRemove === item.id ? $t('downloads.confirm_remove') : $t('settings.rebrand.downloads.remove')}
                aria-describedby={description}
                title={pendingRemove === item.id ? $t('downloads.confirm_remove') : $t('settings.rebrand.downloads.remove')}
              >
                {#if pendingRemove === item.id}
                  <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M5 12l5 5L20 7" />
                  </svg>
                {:else}
                  <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M18 6L6 18M6 6l12 12" />
                  </svg>
                {/if}
              </button>
            {:else if item.status === "complete"}
              <button
                class="action-icon-btn"
                class:confirm-remove={pendingRemove === item.id}
                onclick={() => removeItem(item.id)}
                aria-label={pendingRemove === item.id ? $t('downloads.confirm_remove') : $t('settings.rebrand.downloads.remove')}
                aria-describedby={description}
                title={pendingRemove === item.id ? $t('downloads.confirm_remove') : $t('settings.rebrand.downloads.remove')}
              >
                {#if pendingRemove === item.id}
                  <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M5 12l5 5L20 7" />
                  </svg>
                {:else}
                  <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M18 6L6 18M6 6l12 12" />
                  </svg>
                {/if}
              </button>
            {:else if item.status === "queued"}
              {#if queueIndex !== undefined && grouped.queued.length > 1 && sortBy === "created" && !searchQuery.trim()}
                {#each [-1, 1] as step}
                  {@const nextId = grouped.queued[queueIndex + step]?.id}
                  {@const label = $t(step < 0 ? 'palette.scales.move_up' : 'palette.scales.move_down', { name: item.name })}
                  <button
                    type="button"
                    class="action-icon-btn queue-move"
                    aria-disabled={nextId === undefined}
                    aria-label={label}
                    title={label}
                    onclick={() => moveQueued(item.id, nextId, step < 0 ? "before" : "after")}
                  >
                    <svg aria-hidden="true" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                      <path d={step < 0 ? "M5 15l7-7 7 7" : "M5 9l7 7 7-7"} />
                    </svg>
                  </button>
                {/each}
              {/if}
              <button
                class="action-icon-btn"
                onclick={() => cancelGenericDownload(item.id)}
                aria-describedby={description}
                aria-label={$t('downloads.cancel')}
              >
                <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M18 6L6 18M6 6l12 12" />
                </svg>
              </button>
            {/if}
            <button
              type="button"
              class="action-icon-btn"
              id={`download-details-${item.id}`}
              aria-haspopup="dialog"
              onclick={() => { detailId = item.id; }}
              aria-describedby={description}
              aria-label={$t('downloads.detail.drawer_title')}
              title={$t('downloads.detail.drawer_title')}
            >
              <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <circle cx="12" cy="12" r="10" />
                <line x1="12" y1="16" x2="12" y2="12" />
                <line x1="12" y1="8" x2="12.01" y2="8" />
              </svg>
            </button>
            <span class="item-status" id={statusId} data-status={item.status}>
              {$t(`downloads.status.${item.status}`)}
            </span>
          </div>
        </div>

        <div class="item-meta">
          <PlatformIcon platform={item.platform} size={14} />
          <span class="meta-text">{platformLabel(item.platform, item.url)}</span>
          {#if instagramFolder && item.fileCount}
            <span class="meta-sep" aria-hidden="true">·</span>
            <span class="meta-text">{$t("home.saved_count_other", { count: item.fileCount })}</span>
          {/if}
          {#if item.author}
            <span class="meta-sep" aria-hidden="true">·</span>
            <span class="meta-text meta-author" dir="auto" title={item.author}>{item.author}</span>
          {/if}
          <QueueKindBadge kind={item.queueKind} size={13} />
          {#if formatChip(item)}
            <span class="format-chip" dir="ltr" title={$t('downloads.quality_hint')}>{formatChip(item)}</span>
          {:else if qualityChip(item)}
            <span class="quality-chip" dir="ltr" title={$t('downloads.quality_hint')}>{qualityChip(item)}</span>
          {/if}
          {#if item.status === "complete" && (item.totalBytes || item.downloadedBytes)}
            <span class="meta-sep" aria-hidden="true">·</span>
            <span class="meta-text" dir="ltr">{formatBytes(item.totalBytes ?? item.downloadedBytes)}</span>
          {:else if item.status === "downloading" && !item.totalBytes && plannedSize(item)}
            <span class="meta-sep" aria-hidden="true">·</span>
            <span class="meta-text" dir="ltr">≈ {formatBytes(plannedSize(item)!)}</span>
          {/if}
        </div>

        {#if item.status === "downloading"}
          <DownloadPhases
            phase={item.phase}
            plannedFormats={item.plannedFormats}
            stream={item.stream}
            streamsDone={item.streamsDone}
            fragmentIndex={item.fragmentIndex}
            fragmentCount={item.fragmentCount}
            command={item.command}
            downloadMode={item.downloadMode}
          />
          {#if isTransferPhase(item.phase)}
            <div class="item-stats">
              {#if item.downloadedBytes > 0}
                <span dir="ltr">{formatBytes(item.downloadedBytes)}{#if item.totalBytes}{" / "}{formatBytes(item.totalBytes)}{/if}</span>
                <span class="stats-sep">&middot;</span>
              {/if}
              {#if item.speed > 0}
                <span class="stat-speed" dir="ltr">{formatSpeed(item.speed)}</span>
                {#if formatEta(item.etaSeconds)}
                  <span class="stats-sep">&middot;</span>
                  <span class="eta-pill" dir="ltr">ETA {formatEta(item.etaSeconds)}</span>
                {/if}
              {/if}
              {#if item.peers != null}
                <span class="stats-sep">&middot;</span>
                <span>{$t('downloads.peers', { count: item.peers })}</span>
              {/if}
              {#if elapsedLabel(item)}
                <span class="stats-sep">&middot;</span>
                <span>{elapsedLabel(item)}</span>
              {/if}
              {#if item.speed > 0}
                <DownloadSpeedGraph points={getSpeedHistory(item.id)} />
              {/if}
            </div>
          {/if}
        {:else if item.status === "seeding"}
          <div class="item-stats">
            {#if item.totalBytes}
              <span dir="ltr">{formatBytes(item.totalBytes)}</span>
              <span class="stats-sep">&middot;</span>
            {/if}
            {#if item.speed > 0}
              <span dir="ltr">{formatSpeed(item.speed)}</span>
              <DownloadSpeedGraph points={getSpeedHistory(item.id)} />
            {/if}
          </div>
        {:else if item.status === "paused"}
          {#if item.downloadedBytes > 0}
            <div class="item-stats">
              <span dir="ltr">{formatBytes(item.downloadedBytes)}{#if item.totalBytes}{" / "}{formatBytes(item.totalBytes)}{/if}</span>
            </div>
          {/if}
        {/if}

        {#if item.status === "error" && item.error}
          <RootCauseHint describedBy={description} error={item.error} url={item.url} downloadId={item.id} onRetry={canRetryLocally(item.platform) ? () => retryDownload(item.id) : undefined} />
        {/if}

        {#if item.status !== "queued" && item.status !== "complete"}
          <div class="progress-row" dir="ltr">
            <div class="progress-track">
              <div
                class="progress-fill"
                data-status={item.status}
                class:indeterminate={item.status === "downloading" && (item.percent === null || (item.percent <= 0 && !isTransferPhase(item.phase)))}
                style:width="{item.percent === null ? 0 : item.percent.toFixed(1)}%"
              ></div>
            </div>
            {#if item.percent === null}
              <span class="item-percent">{item.downloadedBytes > 0 ? formatBytes(item.downloadedBytes) : "…"}</span>
            {:else}
              <span class="item-percent">{item.percent.toFixed(0)}%</span>
            {/if}
          </div>
          {#if item.segments && item.segments.length > 1}
            <SegmentProgressBar segments={item.segments} totalBytes={item.totalBytes} paused={item.status === "paused"} />
          {/if}
        {/if}

        {#if item.status !== "queued"}
          <DownloadLog describedBy={description} id={item.id} status={item.status} />
          <DownloadCommand describedBy={description} id={item.id} command={item.command} status={item.status} />
        {/if}
      </div>
    </div>
  </div>
{/snippet}

<FailedLeftoversDialog
  bind:open={leftoversOpen}
  files={leftoverFiles}
  onRemove={(deletePartials) => {
    if (leftoversId !== null) void finishRemove(leftoversId, deletePartials);
  }}
/>

<DownloadDetailDrawer item={detailItem} onClose={() => { detailId = null; }} />

<style>
  .history-archive-count {
    margin: 0 0 var(--space-2);
    font-size: 12px;
    color: var(--text-secondary, var(--text));
  }


  .downloads-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    flex: 1;
    min-height: 0;
    gap: var(--space-4);
    color: var(--text-dim);
  }

  .empty-copy {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1);
    text-align: center;
  }

  .empty-text {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-lg);
    font-weight: 600;
    letter-spacing: var(--track-snug);
    color: var(--text);
  }

  .empty-hint {
    margin: 0;
    max-width: 380px;
    font-size: var(--text-base);
    line-height: var(--leading-base);
    color: var(--text-dim);
  }

  .empty-value {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
  }

  .downloads-page {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4) var(--space-5) var(--space-6);
    max-width: 880px;
    margin: 0 auto;
    width: 100%;
    overflow-y: auto;
    flex: 1;
    min-height: 0;
  }

  .downloads-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    min-height: 28px;
  }

  .downloads-stats {
    font-size: var(--text-sm);
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
  }

  .bulk-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-inline-start: auto;
  }

  .speed-limit-field {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }

  .speed-limit-label {
    font-size: var(--text-sm);
    color: var(--text-dim);
  }

  .speed-limit-selector {
    height: 24px;
    font-size: var(--text-sm);
    padding-inline-start: var(--space-2);
    border-radius: 5px;
  }

  .section-label {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    margin: var(--space-3) 0 0;
    padding: 0 var(--space-1);
    font-size: var(--text-sm);
    font-weight: 600;
    letter-spacing: 0;
    text-transform: none;
    color: var(--text-dim);
  }

  .section-label:first-child {
    margin-top: 0;
  }

  .queue-reorder-hint {
    font-size: var(--text-xs);
    font-weight: 400;
    color: var(--text-faint);
  }

  .filter-pills {
    align-self: flex-start;
  }

  .filter-pill {
    gap: 6px;
  }

  .filter-count {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    font-size: var(--text-caption);
    font-weight: 600;
    line-height: 1;
    border-radius: var(--radius-full);
    background: var(--fill-2);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .filter-pill.active .filter-count {
    background: var(--accent-soft);
    color: var(--accent-hi);
  }

  .download-list {
    display: flex;
    flex-direction: column;
    gap: 0;
  }

  .download-item {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    column-gap: 6px;
    row-gap: var(--space-2);
    padding: var(--space-3) var(--space-3);
    background: var(--surface);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
    border-radius: var(--radius-lg);
    transition: background var(--duration-fast) var(--ease-out);
    contain: content;
    content-visibility: auto;
    contain-intrinsic-size: auto 84px;
  }

  .downloads-done-banner {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    margin-block-end: var(--space-3);
    border-radius: var(--radius-lg);
    background: color-mix(in srgb, var(--success) 10%, var(--surface));
    box-shadow: inset 0 0 0 var(--border-w, 1px) color-mix(in srgb, var(--success) 26%, transparent);
  }

  .downloads-done-copy {
    display: flex;
    flex-direction: column;
    gap: 1px;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }

  .downloads-done-copy strong {
    color: var(--text);
    font-size: var(--text-base);
    font-weight: 600;
  }

  .downloads-filtered-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    padding: var(--space-6) var(--space-4);
    text-align: center;
  }

  .action-icon-btn.mdm-toggle-on {
    background: var(--accent-soft);
    color: var(--accent-hi);
  }

  .download-item + .download-item,
  .queue-drop-zone + .queue-drop-zone .download-item {
    margin-top: var(--space-2);
  }

  @media (hover: hover) {
    .download-item:hover {
      background: var(--surface-hi);
    }
  }

  .download-item[data-status="queued"] .item-name {
    color: var(--text-muted);
  }

  .item-header {
    flex-basis: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    min-height: 24px;
  }

  .download-item > :global(.root-cause),
  .download-item > :global(.download-log) {
    flex-basis: 100%;
  }

  .download-item > :global(.download-log) {
    margin-top: 0;
  }

  .download-item[data-status="complete"] .progress-track {
    display: none;
  }

  .item-header-actions {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }

  .item-header-left {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    flex: 1;
  }

  .queue-thumb {
    width: 44px;
    height: 28px;
    object-fit: cover;
    border-radius: 5px;
    flex-shrink: 0;
    background: var(--fill-2);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
  }

  .item-name {
    font-size: var(--text-base);
    font-weight: 500;
    color: var(--text);
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .action-icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    padding: 0;
    transition: background var(--duration-fast) var(--ease-out), color var(--duration-fast) var(--ease-out);
  }

  @media (hover: hover) {
    .action-icon-btn:hover {
      background: var(--fill-2);
      color: var(--text);
    }
  }

  .action-icon-btn:active {
    background: var(--fill-3);
  }

  .action-icon-btn:focus-visible {
    outline: var(--focus-ring);
    outline-offset: 1px;
  }

  .queue-move[aria-disabled="true"] {
    opacity: 0.4;
    cursor: default;
  }

  .action-icon-btn.reveal-action { width: auto; padding: 0 8px; gap: 6px; color: var(--text); font: inherit; font-size: var(--text-sm); }
  .action-icon-btn.open-action { background: var(--cta); color: var(--on-cta); font-weight: 600; }
  @media (hover: hover) { .action-icon-btn.open-action:hover { background: var(--cta-hover); color: var(--on-cta); } }

  .action-icon-btn svg {
    pointer-events: none;
    width: 15px;
    height: 15px;
  }

  .action-icon-btn.confirm-remove {
    background: var(--danger);
    color: var(--on-status);
    animation: confirm-pulse var(--duration-slow) var(--ease-out);
  }

  @keyframes confirm-pulse {
    from { transform: scale(0.9); }
    to { transform: scale(1); }
  }

  .item-status {
    display: inline-flex;
    align-items: center;
    height: 20px;
    padding: 0 var(--space-2);
    margin-inline-start: var(--space-1);
    font-size: var(--text-xs);
    font-weight: 600;
    border-radius: var(--radius-full);
    background: var(--fill-1);
    color: var(--text-muted);
    white-space: nowrap;
  }

  .item-status[data-status="downloading"] {
    background: var(--accent-soft);
    color: var(--accent-hi);
  }

  .item-status[data-status="complete"] {
    background: color-mix(in srgb, var(--success) 14%, transparent);
    color: var(--success);
  }

  .item-status[data-status="error"] {
    background: color-mix(in srgb, var(--danger) 14%, transparent);
    color: var(--danger);
  }

  .item-status[data-status="queued"] {
    background: var(--fill-1);
    color: var(--text-dim);
  }

  .item-status[data-status="paused"] {
    background: color-mix(in srgb, var(--warning) 14%, transparent);
    color: var(--warning);
  }


  .item-stats {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: var(--text-sm);
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
  }

  .stats-sep {
    opacity: 0.5;
  }


  .eta-pill {
    display: inline-flex;
    align-items: center;
    height: 18px;
    padding: 0 6px;
    border-radius: var(--radius-full);
    background: var(--fill-1);
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
  }

  .progress-track {
    flex: 1 1 200px;
    min-width: 120px;
    height: 4px;
    border-radius: var(--radius-full);
    background: var(--fill-2);
    overflow: hidden;
    margin-top: 2px;
  }

  .download-item[data-status="complete"] .item-percent {
    display: none;
  }

  .progress-fill {
    height: 100%;
    border-radius: var(--radius-full);
    background: var(--accent);
    transition: width var(--duration-base) var(--ease-out);
  }

  .progress-fill[data-status="downloading"] {
    background: var(--accent);
  }

  .progress-fill[data-status="seeding"] {
    background: var(--info);
  }

  .progress-fill[data-status="complete"] {
    background: var(--success);
  }

  .progress-fill[data-status="error"] {
    background: var(--danger);
  }

  .progress-fill[data-status="paused"] {
    background: var(--text-dim);
  }

  .item-percent {
    font-size: var(--text-sm);
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
    min-width: 32px;
    text-align: right;
  }

  .quality-chip {
    display: inline-flex;
    align-items: center;
    height: 18px;
    padding: 0 6px;
    border-radius: 4px;
    background: var(--fill-1);
    color: var(--text-dim);
    font-size: var(--text-caption);
    font-weight: 600;
    flex-shrink: 0;
    letter-spacing: 0.02em;
  }

  .show-more-btn {
    align-self: center;
    margin-top: var(--space-2);
  }

  .history-view {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .history-empty {
    color: var(--text-dim);
    font-size: var(--text-base);
    text-align: center;
    padding: var(--space-6) 0;
  }

  .history-empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-8) var(--space-4);
    color: var(--text-faint);
    text-align: center;
  }

  .history-empty-text {
    margin: 0;
    max-width: 380px;
    font-size: var(--text-base);
    line-height: var(--leading-base);
    color: var(--text-dim);
  }

  .history-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    background: var(--surface);
    border-radius: var(--radius-lg);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
    overflow: hidden;
  }

  .history-item {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: var(--space-2) var(--space-3);
    min-height: var(--row-base);
    position: relative;
    transition: background var(--duration-fast) var(--ease-out);
  }

  .history-item + .history-item::before {
    content: "";
    position: absolute;
    top: 0;
    inset-inline-start: var(--space-3);
    inset-inline-end: 0;
    height: var(--hairline);
    background: var(--separator);
  }

  @media (hover: hover) {
    .history-item:hover {
      background: var(--fill-1);
    }
  }

  .history-item[data-success="false"] .history-title {
    color: var(--text-muted);
  }

  .history-item-head {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  .history-title {
    flex: 1;
    min-width: 0;
    font-size: var(--text-base);
    font-weight: 500;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .history-time {
    flex-shrink: 0;
    font-size: var(--text-sm);
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
  }

  .history-item-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    min-height: 0;
  }

  .history-item-meta:empty {
    display: none;
  }

  .history-meta-chip {
    font-size: var(--text-sm);
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
  }

  .history-meta-error {
    color: var(--danger);
  }

  .history-item-actions {
    display: flex;
    align-items: center;
    gap: 2px;
    margin-inline-start: auto;
  }

  .queue-drop-zone {
    position: relative;
    border-radius: var(--radius-lg);
  }

  .queue-drop-zone:active {
    cursor: grabbing;
  }

  .queue-drop-zone.dragging {
    opacity: 0.4;
  }

  .queue-drop-zone.drop-before::before,
  .queue-drop-zone.drop-after::after {
    content: "";
    position: absolute;
    left: var(--space-2);
    right: var(--space-2);
    height: 2px;
    border-radius: 1px;
    background: var(--accent);
    pointer-events: none;
  }

  .queue-drop-zone.drop-before::before {
    top: -5px;
  }

  .queue-drop-zone.drop-after::after {
    bottom: -5px;
  }

  @media (prefers-reduced-motion: reduce) {
    .download-item,
    .action-icon-btn.confirm-remove {
      transition: none;
      animation: none;
    }
  }

  .download-item {
    display: block;
    padding: var(--space-3);
  }

  .item-row {
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
    min-width: 0;
  }

  .item-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .item-body .item-header {
    flex-basis: auto;
    min-height: 26px;
  }

  .item-meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
    font-size: var(--text-sm);
    color: var(--text-dim);
  }

  .meta-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta-author {
    max-width: 220px;
    color: var(--text-muted);
  }

  .meta-sep {
    color: var(--text-faint);
  }

  .format-chip {
    display: inline-flex;
    align-items: center;
    height: 18px;
    padding: 0 6px;
    border-radius: 4px;
    background: var(--accent-soft);
    color: var(--accent-hi);
    font-size: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.02em;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .stat-speed {
    color: var(--text);
    font-weight: 500;
  }

  .progress-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .progress-row .progress-track {
    flex: 1;
    margin-top: 0;
  }

  .progress-fill.indeterminate {
    width: 30% !important;
    animation: progress-indeterminate 1.4s ease-in-out infinite;
  }

  @keyframes progress-indeterminate {
    0% { transform: translateX(-100%); }
    100% { transform: translateX(340%); }
  }

  @media (prefers-reduced-motion: reduce) {
    .progress-fill.indeterminate { animation: none; width: 8% !important; }
  }

  .download-item[data-status="error"] .item-name {
    color: var(--text);
  }

  @media (max-width: 640px) {
    .item-row { gap: var(--space-2); }
    .item-row :global(.poster) { width: 84px; }
    .item-body :global(.phase-rail) { display: none; }
    .meta-author { max-width: 120px; }
  }

  .queue-controls {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .queue-search {
    flex: 1 1 200px;
    height: 30px;
    padding: 0 var(--space-2);
    border-radius: var(--radius-sm);
    border: var(--hairline) solid var(--content-border);
    background: var(--surface);
    color: var(--text);
    font: inherit;
    font-size: var(--text-sm);
  }

  .custom-speed-input {
    width: 70px;
    height: 24px;
    padding: 0 6px;
    border-radius: 5px;
    border: var(--hairline) solid var(--content-border);
    background: var(--surface);
    color: var(--text);
    font: inherit;
    font-size: var(--text-sm);
  }

  .selection-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    background: var(--surface-mut);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
    font-size: var(--text-sm);
    color: var(--text);
  }

  .selection-btns {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
  }

  .item-select {
    margin-top: 6px;
    flex-shrink: 0;
    accent-color: var(--accent);
  }
</style>
