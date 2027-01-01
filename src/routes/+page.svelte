<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import { open as openExternal } from "@tauri-apps/plugin-shell";
  import { clipboardText } from "$lib/clipboard-text";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { goto, replaceState } from "$app/navigation";
  import { page } from "$app/state";
  import { onMount, tick } from "svelte";
  import BilibiliPreviewExtras from "#components/omnibox/BilibiliPreviewExtras.svelte";
  import DownloadModeSelector from "#components/omnibox/DownloadModeSelector.svelte";
  import QualityPicker from "#components/omnibox/QualityPicker.svelte";
  import FormatSelector from "#components/omnibox/FormatSelector.svelte";
  import CookieAccountPicker from "#components/omnibox/CookieAccountPicker.svelte";
  import OutputLocationPicker from "#components/omnibox/OutputLocationPicker.svelte";
  import OmniboxAdvanced from "#components/omnibox/OmniboxAdvanced.svelte";
  import MediaPreview from "#components/omnibox/MediaPreview.svelte";
  import SearchResults from "#components/omnibox/SearchResults.svelte";
  import P2pSendDialog from "#components/p2p/P2pSendDialog.svelte";
  import P2pReceiveDialog from "#components/p2p/P2pReceiveDialog.svelte";
  import HomeHero from "#components/home/HomeHero.svelte";
  import HomeUrlBar from "#components/home/HomeUrlBar.svelte";
  import HomeInspector from "#components/home/HomeInspector.svelte";
  import HomeDropOverlay from "#components/home/HomeDropOverlay.svelte";
  import ConnectorHint from "#components/home/ConnectorHint.svelte";
  import PlatformLogo from "#components/global/PlatformLogo.svelte";
  import {
    detectPlatformIdFromUrl,
    isKnownCoursePlatform,
    platformLibraryUrl,
    platformName,
    platformVisual,
  } from "$lib/global/platform-visuals";
  import type { SessionStatus, UrlLookup } from "$lib/global/connector-market";
  import { shortcut } from "$lib/platform";
  import FileTreePicker, { type FileTreeEntry } from "#components/download/FileTreePicker.svelte";
  import {
    type OmniState,
    type PlatformInfo,
    type SearchResult,
    type HomeInputMode,
    type MoreAction,
    type HomeArt,
    failedBatchUrls,
    inputFromPrefill,
    instagramLinkHint,
    selectionBlocked,
    isUrl,
  } from "$lib/home/omnibox-controller";
  import { formatBytes } from "$lib/stores/download-store.svelte";
  import { getDownloadStats } from "$lib/stores/download-stats.svelte";
  import { getSettings, updateSettings } from "$lib/stores/settings-store.svelte";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import { onClipboardUrl } from "$lib/stores/clipboard-monitor";
  import { getMediaPreview, clearMediaPreview } from "$lib/stores/media-preview-store.svelte";
  import { clearPendingExternalPrefill, getPendingExternalPrefill, type ExternalUrlEvent } from "$lib/stores/external-url-store.svelte";
  import { getOmniboxDraftUrl, setOmniboxDraftUrl } from "$lib/stores/omnibox-draft-store.svelte";
  import { linksFromPaste, singleLinkInShareText } from "$lib/home/paste-links";
  import { trackFocusReplacement } from "$lib/focus-replacement";
  import { videoOrListLink } from "$lib/home/video-or-list";
  import VideoOrListChoice from "#components/omnibox/VideoOrListChoice.svelte";
  import { t } from "$lib/i18n";
  import { translateBackendError } from "$lib/error-translate";
  import { platformDisplayName } from "$lib/platform-display-names";
  import { browserMayHelp, classifyError, type ErrorKind } from "$lib/home/friendly-error";
  import { guideSite } from "$lib/home/login-guide";
  import LoginGuide from "#components/download/LoginGuide.svelte";
  import { pluralKey, splitLink } from "$lib/home/plural";
  import { applyRuleToDownloadOptions, selectDownloadQuality, shouldMergeAudio, type RuleThen } from "$lib/download-rule-options";
  import { focusWhenReady, parseHomeTarget } from "$lib/settings-navigation";

  type DownloadStarted = {
    id: number;
    title: string;
  };

  type FormatInfo = {
    format_id: string;
    ext: string;
    resolution: string | null;
    width: number | null;
    height: number | null;
    fps: number | null;
    vcodec: string | null;
    acodec: string | null;
    filesize: number | null;
    tbr: number | null;
    has_video: boolean;
    has_audio: boolean;
    format_note: string | null;
    language?: string | null;
  };


  let url = $state(getOmniboxDraftUrl());
  let homeInputMode = $state<HomeInputMode>("url");
  let omniState = $state<OmniState>({ kind: "idle" });
  let debounceTimer = $state<ReturnType<typeof setTimeout> | null>(null);
  let downloadMode = $state<"auto" | "audio" | "mute">("auto");
  let downloadModeExplicit = $state(false);
  let selectedQuality = $state("best");
  let clipStart = $state("");
  let clipEnd = $state("");
  let scheduleAt = $state("");
  let scheduleStop = $state("");
  let playlistEntries = $state<{ index: number; title: string; url: string; archived?: boolean }[]>([]);
  let selectedPlaylistItems = $state<Set<number>>(new Set());
  let playlistLoading = $state(false);
  let listChoice = $state<"video" | "list">("video");
  let thumbnailsOnly = $state(false);
  let videoOrList = $derived(videoOrListLink(url.trim()));
  let torrentError = $state("");
  let torrentEntries = $state<{ index: number; path: string; size_bytes: number }[]>([]);
  let selectedTorrentFiles = $state<Set<number>>(new Set());
  let torrentLoading = $state(false);
  let patternPreview = $state<{ count: number; first: string; last: string } | null>(null);
  let zipEntries = $state<FileTreeEntry[]>([]);
  let selectedZipFiles = $state<Set<number>>(new Set());
  let zipTotalBytes = $state(0);
  let zipLoading = $state(false);
  let zipExtracting = $state(false);
  let remoteClipProbe = $state<{ format: string; duration_seconds: number; total_bytes: number } | null>(null);
  let remoteClipLoading = $state(false);
  let remoteClipBusy = $state(false);
  let remoteClipStart = $state("0");
  let remoteClipEnd = $state("30");
  let selectedFormatId = $state<string | null>(null);
  let customFormatsOpen = $state(false);
  let selectedAudioLanguage = $state<string | null>(null);
  let formats = $state<FormatInfo[]>([]);
  let loadingFormats = $state(false);
  let formatError = $state<string | null>(null);
  let formatFetchGeneration = $state(0);
  let referer = $state("");
  let selectedOutputDir = $state("");

  let availableHeights = $derived(
    formats.length > 0
      ? [...new Set(
          formats
            .filter(f => f.has_video && typeof f.height === "number" && f.height > 0)
            .map(f => f.height as number)
        )].sort((a, b) => b - a)
      : null
  );
  let hasAudioOnly = $derived(
    formats.some(f => f.has_audio && !f.has_video)
  );
  let mergeAudio = $derived(shouldMergeAudio(formats, selectedFormatId, downloadMode));

  type CookieAccount = {
    slug: string;
    alias: string;
    captured_at_ms: number;
    cookie_count: number;
    last_used_at_ms: number | null;
  };
  let cookieAccounts = $state<CookieAccount[]>([]);
  let cookieAccountsLoading = $state(false);
  let selectedCookieSlug = $state<string | null>(null);
  let cookieHint = $state<"stale" | "expired" | null>(null);
  let advancedMode = $state(false);

  const FIRST_RUN_KEY = "omniget.home.terms_seen_v1";
  const FIRST_WIN_KEY = "omniget.home.first_win_celebrated_v1";
  const SETUP_PILL_DISMISSED_KEY = "omniget.home.setup_pill_dismissed_v1";
  const SPEED_TEST_URL = "https://speed.cloudflare.com/__down?bytes=5242880";
  const SITES_URL = "https://github.com/yt-dlp/yt-dlp/blob/master/supportedsites.md";
  const LOOP_TIP_KEYS = [
    "home.loop_tip_search",
    "home.loop_tip_courses",
    "home.loop_tip_batch",
    "home.loop_tip_drop",
  ] as const;

  let firstRun = $state(readFirstRun());
  let loopTipIndex = $state(-1);
  let clipboardUrl = $state<string | null>(null);
  let setupPillVisible = $state(false);
  let courseHelperId = $state<string | null>(null);
  let courseSession = $state<SessionStatus | null>(null);
  let courseLoading = $state(false);
  let courseByHand = $state(false);

  function readFirstRun(): boolean {
    try { return localStorage.getItem(FIRST_RUN_KEY) !== "1"; } catch { return false; }
  }
  function hasCelebratedFirstWin(): boolean {
    try { return localStorage.getItem(FIRST_WIN_KEY) === "1"; } catch { return false; }
  }
  function markFirstWinCelebrated() {
    try { localStorage.setItem(FIRST_WIN_KEY, "1"); } catch {}
  }
  function isSetupPillDismissed(): boolean {
    try { return localStorage.getItem(SETUP_PILL_DISMISSED_KEY) === "1"; } catch { return true; }
  }
  function dismissSetupPill() {
    setupPillVisible = false;
    try { localStorage.setItem(SETUP_PILL_DISMISSED_KEY, "1"); } catch {}
  }
  function markStarted() {
    firstRun = false;
    try { localStorage.setItem(FIRST_RUN_KEY, "1"); } catch {}
  }
  function openSupportedSites() {
    void openExternal(SITES_URL).catch(() => {});
  }
  function cycleLoopTip() {
    if (omniState.kind !== "idle") return;
    loopTipIndex = (loopTipIndex + 1) % LOOP_TIP_KEYS.length;
  }

  let loopTipText = $derived.by(() => {
    if (loopTipIndex < 0 || omniState.kind !== "idle") return "";
    const key = LOOP_TIP_KEYS[loopTipIndex];
    if (key === "home.loop_tip_search") {
      return $t(key, { key: shortcut("K") }) as string;
    }
    return $t(key) as string;
  });

  function resolveCourseId(info: PlatformInfo, rawUrl: string): string | null {
    if (info.content_type === "course") {
      const fromId = info.content_id?.trim().toLowerCase();
      if (fromId) return fromId;
      if (info.platform.startsWith("course:")) return info.platform.slice("course:".length);
      return detectPlatformIdFromUrl(rawUrl) ?? "course";
    }
    const byUrl = detectPlatformIdFromUrl(rawUrl);
    return byUrl && isKnownCoursePlatform(byUrl) ? byUrl : null;
  }

  let detectedCourseId = $derived(
    omniState.kind === "detected" ? resolveCourseId(omniState.info, url.trim()) : null,
  );
  let detectedCourseName = $derived(detectedCourseId ? platformName(detectedCourseId) : "");
  let detectedCourseLibraryUrl = $derived(detectedCourseId ? platformLibraryUrl(detectedCourseId) : null);
  let detectedCourseVisual = $derived(detectedCourseId ? platformVisual(detectedCourseId) : null);

  let success = $state<{ first: boolean; folder: string; milestone?: boolean } | null>(null);
  let successLink = $state<HTMLAnchorElement | null>(null);
  let retryButton = $state<HTMLButtonElement | null>(null);
  let successFocused = $state(false);
  function flashSuccess(first: boolean, folder: string, milestone = false) {
    success = { first, folder, milestone };
  }

  $effect(() => {
    if (!success || successFocused) return;
    const timer = setTimeout(() => { success = null; }, success.first || success.milestone ? 6500 : 4000);
    return () => clearTimeout(timer);
  });

  let urlInput = $state<HTMLInputElement | null>(null);
  let dragging = $state(false);
  let errorCopied = $state(false);
  let mediaPreview = $derived(getMediaPreview());
  let dlStats = $derived(getDownloadStats());
  const initialTotalDownloads = getDownloadStats().totalDownloads;
  let pendingExternalPrefill = $derived(getPendingExternalPrefill());
  let previewImageLoading = $state(true);
  let showP2pSendDialog = $state(false);
  let p2pReceiveCode = $state<string | null>(null);
  let p2pReceiveUrl = $state("");
  let externalNotice = $state<ExternalUrlEvent | null>(null);
  let lastExternalPrefillId = $state<number | null>(null);
  let pendingAutoDownload = $state(false);
  let submission = $state.raw<OmniState | null>(null);
  let submitting = $derived(submission === omniState);
  let errorCopyTimer: ReturnType<typeof setTimeout> | undefined;

  onMount(() => {
    let disposed = false;
    const offClipboardUrl = onClipboardUrl((detectedUrl) => {
      if (omniState.kind === "preparing") return;
      clipboardUrl = null;
      url = detectedUrl;
      const settings = getSettings();
      const autoDownload = !!(settings?.download.auto_download_on_paste && settings?.download.clipboard_detection);
      handleInput(true, autoDownload);
    });

    if (url.trim()) {
      queueMicrotask(() => {
        if (lastExternalPrefillId === null) handleInput(true);
      });
    } else {
      // Single-shot clipboard probe on arrival so first-time users can paste in 1 click without polling.
      void (async () => {
        const clip = await clipboardText();
        if (disposed || url.trim()) return;
        const trimmed = clip.trim();
        const found = linksFromPaste(trimmed);
        if (found.length > 0 && /^https?:\/\//i.test(found[0])) {
          clipboardUrl = found[0];
        }
      })();
    }

    if (!isSetupPillDismissed()) {
      void invoke<{ enabled?: boolean; paired?: boolean }>("get_bridge_info")
        .then((info) => {
          if (!disposed && info && !info.paired && !isSetupPillDismissed()) {
            setupPillVisible = true;
          }
        })
        .catch(() => {});
    }

    if (page.url.searchParams.get("autofocus") === "1") {
      queueMicrotask(() => urlInput?.focus());
    }

    return () => {
      disposed = true;
      offClipboardUrl();
      submission = null;
      if (debounceTimer) clearTimeout(debounceTimer);
      clearTimeout(errorCopyTimer);
    };
  });

  $effect(() => {
    if (dlStats.totalDownloads > initialTotalDownloads && !hasCelebratedFirstWin()) {
      markFirstWinCelebrated();
      markStarted();
      const folder = getSettings()?.download.default_output_dir ?? "";
      flashSuccess(true, folder, true);
    }
  });

  $effect(() => {
    setOmniboxDraftUrl(url);
  });

  const AUTO_DOWNLOAD_DELAY_MS = 2000;

  $effect(() => {
    if (!pendingAutoDownload || omniState.kind === "detecting") return;
    if (omniState.kind !== "detected" || omniState.info.platform === "p2p" || detectedCourseId) {
      pendingAutoDownload = false;
      return;
    }
    if (downloadBlocked || submitting) return;
    const timer = setTimeout(() => {
      showToast("info", $t("toast.auto_download_started"));
      void submitDownloads();
    }, AUTO_DOWNLOAD_DELAY_MS);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    if (mediaPreview) {
      previewImageLoading = true;
    }
  });

  $effect(() => {
    const incoming = pendingExternalPrefill;
    if (!incoming || incoming.id === lastExternalPrefillId) {
      return;
    }

    lastExternalPrefillId = incoming.id;
    clearPendingExternalPrefill(incoming.id);
    externalNotice = incoming;

    const input = inputFromPrefill(incoming);
    if (!input) return;
    url = input.url;
    handleInput(true, input.pasted);
  });


  function isValidTimeBound(v: string): boolean {
    return /^(\d+:)?\d{1,2}:\d{1,2}(\.\d+)?$|^\d+(\.\d+)?$/.test(v.trim());
  }

  function buildTimeRange(): string | null {
    const s = clipStart.trim();
    const e = clipEnd.trim();
    if (!s && !e) return null;
    if (s && !isValidTimeBound(s)) return null;
    if (e && !isValidTimeBound(e)) return null;
    return `${s || "0"}-${e || "inf"}`;
  }

  function toEpochMs(v: string): number | null {
    if (!v) return null;
    const ms = new Date(v.includes("T") ? v : `${v}T00:00`).getTime();
    if (Number.isNaN(ms)) return null;
    return ms;
  }

  function schedulePart(v: string, part: "date" | "time"): string {
    if (!v) return "";
    const [date, time = ""] = v.split("T");
    return part === "date" ? date : time;
  }

  function withSchedulePart(current: string, part: "date" | "time", value: string): string {
    const pad = (n: number) => String(n).padStart(2, "0");
    let [date, time = ""] = current ? current.split("T") : ["", ""];
    if (part === "date") date = value;
    else time = value;
    if (!date && !time) return "";
    if (!date) {
      const now = new Date();
      date = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
    }
    if (!time) time = "00:00";
    return `${date}T${time}`;
  }

  function setSchedulePreset(kind: "1h" | "tonight" | "1d") {
    const d = new Date();
    if (kind === "1h") d.setHours(d.getHours() + 1);
    else if (kind === "1d") d.setDate(d.getDate() + 1);
    else {
      d.setHours(22, 0, 0, 0);
      if (d.getTime() < Date.now()) d.setDate(d.getDate() + 1);
    }
    const pad = (n: number) => String(n).padStart(2, "0");
    scheduleAt = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  function handleInput(immediate = false, pasted = false) {
    pendingAutoDownload = false;
    if (externalNotice?.url !== url) externalNotice = null;
    if (debounceTimer) clearTimeout(debounceTimer);
    success = null;
    successFocused = false;
    clearMediaPreview();
    clipStart = "";
    clipEnd = "";
    scheduleAt = "";
    scheduleStop = "";
    cookieHint = null;
    playlistEntries = [];
    selectedPlaylistItems = new Set();
    playlistLoading = false;
    listChoice = "video";
    torrentEntries = [];
    torrentError = "";
    selectedTorrentFiles = new Set();
    torrentLoading = false;
    patternPreview = null;
    zipEntries = [];
    selectedZipFiles = new Set();
    zipTotalBytes = 0;
    zipLoading = false;
    remoteClipProbe = null;
    remoteClipLoading = false;
    cookieAccounts = [];
    cookieAccountsLoading = false;
    selectedCookieSlug = null;
    courseHelperId = null;
    courseSession = null;
    courseLoading = false;
    courseByHand = false;
    const currentSettings = getSettings();
    const saved = currentSettings?.last_download_options;
    const savedMode = saved?.mode;
    const settingsQuality = currentSettings?.download.video_quality;
    selectedQuality = settingsQuality && typeof settingsQuality === "string"
      ? settingsQuality
      : "best";
    downloadMode = savedMode === "audio" || savedMode === "mute" ? savedMode : "auto";
    downloadModeExplicit = false;
    clearFormatSelection();
    selectedAudioLanguage = null;
    formats = [];
    loadingFormats = false;
    formatError = null;
    formatFetchGeneration++;
    referer = "";

    let trimmed = url.trim();
    if (!trimmed) {
      omniState = { kind: "idle" };
      return;
    }

    const urls = linksFromPaste(trimmed);
    const shared = singleLinkInShareText(trimmed);
    if (shared) {
      url = shared;
      trimmed = shared;
    }

    if (urls.length > 1) {
      omniState = { kind: "batch", urls };
      return;
    }

    if (/^https?:\/\/\S+(?:\[[^\]\s]+\]|\{[^}\s]+,[^}\s]+\})/i.test(trimmed)) {
      omniState = { kind: "detecting" };
      debounceTimer = setTimeout(() => {
        void expandPatternInput(trimmed);
      }, 250);
      return;
    }

    if (isUrl(trimmed)) {
      omniState = { kind: "detecting" };
      pendingAutoDownload = pasted && !!getSettings()?.download.auto_download_on_paste;
      if (immediate) {
        detectPlatform(trimmed);
      } else {
        debounceTimer = setTimeout(() => {
          detectPlatform(trimmed);
        }, 120);
      }
      return;
    }

    if (trimmed.length >= 2) {
      omniState = { kind: "searching" };
      debounceTimer = setTimeout(() => {
        performSearch(trimmed);
      }, 280);
    } else {
      omniState = { kind: "idle" };
    }
  }

  function currentInput(value: string) {
    const request = omniState;
    return () => omniState === request && url.trim() === value;
  }

  async function detectPlatform(value: string) {
    const isCurrent = currentInput(value);
    try {
      const result = await invoke<PlatformInfo>("detect_platform", { url: value });
      if (!isCurrent()) return;
      const courseId = resolveCourseId(result, value);
      if (courseId) {
        omniState = {
          kind: "detected",
          info: {
            ...result,
            supported: true,
            content_type: "course",
            content_id: result.content_id ?? courseId,
          },
        };
        const isCurrentCourse = currentInput(value);
        courseLoading = true;
        const [lookup, session] = await Promise.all([
          invoke<UrlLookup>("gd_connector_for_url", { url: value }).catch(() => null),
          invoke<SessionStatus>("gd_session_status", { connectorId: courseId }).catch(() => null),
        ]);
        if (!isCurrentCourse()) return;
        courseHelperId = lookup && !lookup.installed && lookup.catalog?.compatible ? lookup.catalog.id : null;
        courseSession = session;
        courseByHand = !!lookup && !lookup.installed && !lookup.catalog?.compatible;
        courseLoading = false;
        return;
      }
      if (result.supported) {
        omniState = { kind: "detected", info: result };
        invoke("prefetch_media_info", { url: value }).catch(() => {});
        loadCookieAccounts(value);
        if (result.content_type === "playlist" && !videoOrListLink(value)) {
          loadPlaylistEntries(value);
        }
        if (isTorrentUrl(value)) {
          loadTorrentContents(value);
        }
      } else {
        omniState = {
          kind: "unsupported",
          instagramHint: instagramLinkHint(result),
        };
      }
    } catch {
      if (isCurrent()) {
        omniState = { kind: "unsupported" };
      }
    }
  }

  async function openCourseFromHome(isCurrent: () => boolean) {
    const value = url.trim();
    if (!value) return;
    if (courseHelperId) {
      await invoke("gd_market_install", { id: courseHelperId }).catch(() => {});
      if (!isCurrent() || url.trim() !== value) return;
    }
    await goto(`/global?url=${encodeURIComponent(value)}&auto=1`);
  }

  function applyStarterUrl(target: string) {
    clipboardUrl = null;
    url = target;
    handleInput(true);
    urlInput?.focus();
  }

  async function loadPlaylistEntries(targetUrl: string) {
    const isCurrent = currentInput(targetUrl);
    playlistEntries = [];
    selectedPlaylistItems = new Set();
    playlistLoading = true;
    try {
      const entries = await invoke<{ index: number; title: string; url: string; archived?: boolean }[]>(
        "playlist_entries",
        { url: targetUrl }
      );
      if (!isCurrent()) return;
      playlistEntries = entries;
      selectedPlaylistItems = new Set(entries.filter((e) => !e.archived).map((e) => e.index));
    } catch {
      if (!isCurrent()) return;
      playlistEntries = [];
    } finally {
      if (isCurrent()) playlistLoading = false;
    }
  }

  function scrollHomeByPage(e: KeyboardEvent) {
    if (e.key !== "PageDown" && e.key !== "PageUp") return;
    const area = e.currentTarget as HTMLElement;
    area.scrollBy({ top: (e.key === "PageDown" ? 1 : -1) * area.clientHeight * 0.9 });
    e.preventDefault();
  }

  function chooseVideoOrList(next: "video" | "list") {
    listChoice = next;
    if (next === "list") {
      clearFormatSelection();
      selectedAudioLanguage = null;
    }
    if (next === "list" && playlistEntries.length === 0 && !playlistLoading) {
      loadPlaylistEntries(url.trim());
    }
  }

  function togglePlaylistItem(idx: number) {
    const next = new Set(selectedPlaylistItems);
    if (next.has(idx)) next.delete(idx);
    else next.add(idx);
    selectedPlaylistItems = next;
  }

  function selectAllPlaylist() {
    selectedPlaylistItems = new Set(playlistEntries.map((e) => e.index));
  }

  function selectNonePlaylist() {
    selectedPlaylistItems = new Set();
  }

  function isTorrentUrl(value: string): boolean {
    const v = value.trim().toLowerCase();
    return v.startsWith("magnet:") || v.endsWith(".torrent");
  }

  async function loadTorrentContents(targetUrl: string) {
    const isCurrent = currentInput(targetUrl);
    torrentEntries = [];
    selectedTorrentFiles = new Set();
    torrentLoading = true;
    torrentError = "";
    try {
      const entries = await invoke<{ index: number; path: string; size_bytes: number }[]>(
        "torrent_contents",
        { url: targetUrl }
      );
      if (!isCurrent()) return;
      torrentEntries = entries;
      selectedTorrentFiles = new Set(entries.map((e) => e.index));
    } catch (e) {
      if (!isCurrent()) return;
      torrentEntries = [];
      torrentError = translateBackendError(typeof e === "string" ? e : String((e as { message?: string })?.message ?? e), $t, $t);
    } finally {
      if (isCurrent()) torrentLoading = false;
    }
  }

  async function expandPatternInput(pattern: string) {
    const isCurrent = currentInput(pattern);
    try {
      const res = await invoke<{ urls: string[]; total_count: number; has_tokens: boolean }>(
        "expand_url_pattern",
        { pattern, maxUrls: 500 },
      );
      if (!isCurrent()) return;
      if (res.has_tokens && res.urls.length > 1) {
        patternPreview = {
          count: res.total_count,
          first: res.urls[0],
          last: res.urls[res.urls.length - 1],
        };
        omniState = { kind: "batch", urls: res.urls };
        return;
      }
    } catch {}
    if (isCurrent()) {
      void detectPlatform(pattern);
    }
  }

  function isZipUrl(value: string): boolean {
    try {
      const u = new URL(value.trim());
      return u.pathname.toLowerCase().endsWith(".zip");
    } catch {
      return false;
    }
  }

  function isDirectClipUrl(value: string): boolean {
    try {
      const p = new URL(value.trim()).pathname.toLowerCase();
      return p.endsWith(".mp4") || p.endsWith(".m4v") || p.endsWith(".mov") || p.endsWith(".webm");
    } catch {
      return false;
    }
  }

  async function inspectRemoteZip() {
    const targetUrl = url.trim();
    if (!targetUrl || zipLoading) return;
    zipLoading = true;
    try {
      const manifest = await invoke<{
        total_bytes: number;
        entries: { index: number; path: string; uncompressed_size: number; compressed_size: number; is_dir: boolean; encrypted: boolean }[];
      }>("remote_zip_inspect", { url: targetUrl, headers: null });
      if (url.trim() !== targetUrl) return;
      zipTotalBytes = manifest.total_bytes;
      const files = manifest.entries
        .filter((e) => !e.is_dir)
        .map((e) => ({
          index: e.index,
          path: e.path,
          size_bytes: e.uncompressed_size,
          meta: e.encrypted ? "encrypted" : undefined,
        }));
      zipEntries = files;
      selectedZipFiles = new Set(files.map((f) => f.index));
    } catch (e: unknown) {
      const msg = typeof e === "string" ? e : (e as { message?: string })?.message ?? ($t("common.error") as string);
      showToast("error", msg);
    } finally {
      zipLoading = false;
    }
  }

  async function extractSelectedZip() {
    const targetUrl = url.trim();
    const outDir = selectedOutputDir || getSettings()?.download.default_output_dir || "";
    if (!targetUrl || !outDir || zipExtracting || selectedZipFiles.size === 0) return;
    zipExtracting = true;
    try {
      const res = await invoke<{ extracted_files: string[]; total_bytes_fetched: number; archive_total_bytes: number }>(
        "remote_zip_extract",
        {
          url: targetUrl,
          indices: [...selectedZipFiles].sort((a, b) => a - b),
          outputDir: outDir,
          headers: null,
        },
      );
      showToast(
        "success",
        $t("omnibox.remote_zip_extracted", {
          count: res.extracted_files.length,
          fetched: formatBytes(res.total_bytes_fetched),
        }) as string,
      );
    } catch (e: unknown) {
      const msg = typeof e === "string" ? e : (e as { message?: string })?.message ?? ($t("common.error") as string);
      showToast("error", msg);
    } finally {
      zipExtracting = false;
    }
  }

  async function probeRemoteClip() {
    const targetUrl = url.trim();
    if (!targetUrl || remoteClipLoading) return;
    remoteClipLoading = true;
    try {
      const probe = await invoke<{ format: string; duration_seconds: number; total_bytes: number }>(
        "remote_clip_probe",
        { url: targetUrl },
      );
      if (url.trim() !== targetUrl) return;
      remoteClipProbe = probe;
      remoteClipStart = "0";
      remoteClipEnd = String(Math.min(30, Math.max(1, Math.floor(probe.duration_seconds))));
    } catch (e: unknown) {
      const msg = typeof e === "string" ? e : (e as { message?: string })?.message ?? ($t("common.error") as string);
      showToast("error", msg);
    } finally {
      remoteClipLoading = false;
    }
  }

  async function downloadRemoteClip() {
    const targetUrl = url.trim();
    const outDir = selectedOutputDir || getSettings()?.download.default_output_dir || "";
    const startSec = Math.max(0, Number(remoteClipStart) || 0);
    const endSec = Number(remoteClipEnd) || 0;
    if (!targetUrl || !outDir || remoteClipBusy || endSec <= startSec) return;
    remoteClipBusy = true;
    try {
      const res = await invoke<{ filePath: string; bytesWritten: number }>(
        "remote_clip_download",
        { url: targetUrl, startSec, endSec, outputDir: outDir },
      );
      showToast(
        "success",
        $t("omnibox.remote_clip_saved", { size: formatBytes(res.bytesWritten) }) as string,
      );
      flashSuccess(false, outDir);
    } catch (e: unknown) {
      const msg = typeof e === "string" ? e : (e as { message?: string })?.message ?? ($t("common.error") as string);
      showToast("error", msg);
    } finally {
      remoteClipBusy = false;
    }
  }

  async function loadCookieAccounts(targetUrl: string) {
    const isCurrent = currentInput(targetUrl);
    cookieAccountsLoading = true;
    try {
      const result = await invoke<{ domain: string; accounts: CookieAccount[] }>(
        "cookies_accounts_for_url",
        { url: targetUrl }
      );
      if (!isCurrent()) return;
      const accounts = result.accounts.slice().sort((a, b) => {
        const lhs = a.last_used_at_ms ?? a.captured_at_ms;
        const rhs = b.last_used_at_ms ?? b.captured_at_ms;
        return rhs - lhs;
      });
      cookieAccounts = accounts;
      selectedCookieSlug = accounts[0]?.slug ?? null;
      cookieHint = null;
      cookieAccountsLoading = false;
      if (accounts.length > 0) {
        try {
          const h = await invoke<{ items: { domain: string; slug: string; status: string }[] }>(
            "cookies_health"
          );
          if (!isCurrent()) return;
          const slug = selectedCookieSlug ?? "_default";
          const item =
            h.items.find((it) => it.domain === result.domain && it.slug === slug) ??
            h.items.find((it) => it.domain === result.domain);
          if (item && item.status !== "fresh") {
            cookieHint = item.status === "expired" ? "expired" : "stale";
          }
        } catch {}
      }
    } catch {
      if (!isCurrent()) return;
      cookieAccounts = [];
      cookieAccountsLoading = false;
      selectedCookieSlug = null;
      cookieHint = null;
    }
  }

  async function performSearch(query: string) {
    try {
      const results = await invoke<SearchResult[]>("search_videos", {
        query,
        platform: "youtube",
        maxResults: 6,
      });
      if (url.trim() !== query) return;
      if (results.length > 0) {
        omniState = { kind: "search-results", results };
      } else {
        omniState = { kind: "search-empty" };
      }
    } catch {
      if (url.trim() === query) {
        omniState = { kind: "search-empty" };
      }
    }
  }

  function selectSearchResult(result: SearchResult) {
    url = result.url;
    omniState = { kind: "detecting" };
    detectPlatform(result.url);
  }

  function getContentTypeLabel(contentType: string | null): string {
    if (!contentType) return $t("omnibox.content_type.unknown");
    const key = `omnibox.content_type.${contentType}`;
    const result = $t(key);
    if (result === key) return $t("omnibox.content_type.unknown");
    return result;
  }


  async function loadFormats() {
    if (loadingFormats || formats.length > 0) return;
    const targetUrl = url.trim();
    if (!targetUrl) {
      formatError = $t("omnibox.formats_error");
      return;
    }
    loadingFormats = true;
    formatError = null;
    const gen = ++formatFetchGeneration;
    try {
      const result = await invoke<FormatInfo[]>("get_media_formats", { url: targetUrl });
      if (gen !== formatFetchGeneration) return;
      formats = result;
      if (result.length === 0) {
        formatError = $t("omnibox.no_formats");
      }
    } catch (e: any) {
      if (gen !== formatFetchGeneration) return;
      formats = [];
      const msg = typeof e === "string" ? e : e.message ?? "";
      formatError = msg ? translateBackendError(msg, $t) : $t("omnibox.formats_error");
    } finally {
      if (gen === formatFetchGeneration) loadingFormats = false;
    }
  }

  function selectFormat(formatId: string) {
    const format = formats.find(f => f.format_id === formatId);
    if (!format) return;
    if (format.has_audio && !format.has_video) downloadMode = "audio";
    else if (format.has_video && downloadMode === "audio") downloadMode = "auto";
    downloadModeExplicit = true;
    selectedFormatId = formatId;
  }

  function clearFormatSelection() {
    customFormatsOpen = false;
    selectedFormatId = null;
  }

  function onModeChange() {
    clearFormatSelection();
    downloadModeExplicit = true;
  }

  function selectQuality(choice: string) {
    const next = selectDownloadQuality(downloadMode, selectedQuality, choice);
    downloadMode = next.mode;
    selectedQuality = next.quality;
    onModeChange();
  }

  function presetBest() {
    downloadMode = "auto";
    selectQuality("best");
  }

  function persistLastDownloadOptions() {
    const saved = getSettings()?.last_download_options;
    const nextMode = downloadMode;
    if (saved?.mode === nextMode) return;
    updateSettings({
      last_download_options: {
        mode: nextMode,
        quality: saved?.quality ?? "best",
      },
    }).catch(() => {});
  }

  function wantsList(info: PlatformInfo): boolean {
    return info.content_type === "playlist" && (!videoOrList || listChoice === "list");
  }

  let downloadBlocked = $derived(
    omniState.kind === "detected" && (
      courseLoading ||
      (omniState.info.platform === "instagram" && cookieAccountsLoading) ||
      (wantsList(omniState.info) && selectionBlocked(playlistLoading, playlistEntries.length, selectedPlaylistItems.size, true)) ||
      selectionBlocked(torrentLoading, torrentEntries.length, selectedTorrentFiles.size)
    )
  );

  async function submitDownloads(event?: MouseEvent) {
    if (submitting || downloadBlocked || (omniState.kind !== "detected" && omniState.kind !== "batch")) return;
    const finishFocus = trackFocusReplacement(event?.currentTarget);
    pendingAutoDownload = false;
    const request = omniState;
    submission = request;
    const isCurrent = () => submission === request && omniState === request;
    try {
      if (request.kind === "batch") await handleBatchDownload(request.urls, isCurrent);
      else if (detectedCourseId) await openCourseFromHome(isCurrent);
      else await handleAction(request.info, isCurrent);
    } finally {
      if (finishFocus) {
        await tick();
        const result = retryButton ?? (success && !success.milestone ? successLink : null);
        finishFocus(submission === request ? result : null);
      }
      if (submission === request) submission = null;
    }
  }

  async function handleAction(info: PlatformInfo, isCurrent: () => boolean) {
    if (info.platform === "p2p") {
      const trimmed = url.trim();
      const code = trimmed.replace(/^p2p:/, "");
      p2pReceiveUrl = trimmed;
      p2pReceiveCode = code;
      return;
    }

    const settings = getSettings();
    const hasExplicitOutputDir = !!selectedOutputDir;

    let outputDir =
      selectedOutputDir || settings?.download.default_output_dir || "";

    if (
      (!hasExplicitOutputDir &&
        settings?.download.always_ask_path &&
        !settings?.download.auto_download_on_paste) ||
      !outputDir
    ) {
      const selected = await open({
        directory: true,
        title: $t("settings.download.default_output_dir"),
      });

      if (!selected || !isCurrent()) return;

      outputDir = selected;
    }

    const currentUrl = url.trim();
    const platform = info.platform;

    const manualHeight = mergeAudio ? formats.find(f => f.format_id === selectedFormatId)?.height : null;
    const choice = {
      outputDir,
      outputDirExplicit: hasExplicitOutputDir,
      mode: downloadMode,
      modeExplicit: downloadModeExplicit,
      quality: manualHeight ? `${manualHeight}p` : selectedQuality,
      formatId: selectedFormatId,
    };
    const includeAudio = mergeAudio;
    const audioLanguage = selectedFormatId && !includeAudio ? null : selectedAudioLanguage;
    let options = applyRuleToDownloadOptions(choice, null);

    try {
      const hit = await invoke<{
        name: string;
        then: RuleThen;
      } | null>("preview_rule_match", {
        url: currentUrl,
        platform,
      });

      if (!isCurrent()) return;
      if (hit) {
        options = applyRuleToDownloadOptions(choice, hit.then);

        showToast(
          "info",
          $t("omnibox.rule_applied", { name: hit.name }) as string,
        );
      }
    } catch {
    }

    if (!isCurrent()) return;
    const snapshot = {
      duration_secs: mediaPreview?.duration_seconds ?? null,
      chapters: [],
      sha256: null,
      title: mediaPreview?.title ?? null,
    };

    try {
      const mudou = await invoke<string | null>("check_media_changed", {
        url: currentUrl,
        current: snapshot,
      });

      if (!isCurrent()) return;
      if (mudou) {
        showToast(
          "info",
          $t("omnibox.media_changed", { summary: mudou }) as string,
        );
      }
    } catch {
    }

    if (!isCurrent() || downloadBlocked) return;
    const isPlaylist = wantsList(info) && playlistEntries.length > 0;
    const isTorrent = torrentEntries.length > 0;
    void invoke("record_media_snapshot", {
      url: currentUrl,
      snapshot,
    }).catch(() => {});

    omniState = { kind: "preparing", platform };
    const preparing = omniState;
    externalNotice = null;
    url = "";

    try {
      await invoke<DownloadStarted>("download_from_url", {
        url: currentUrl,
        outputDir: options.outputDir,
        downloadMode: options.downloadMode,
        quality: options.quality,
        formatId: choice.formatId,
        mergeAudio: includeAudio,
        audioLanguage,
        referer: referer.trim() || null,
        cookieSlug: selectedCookieSlug,
        timeRange: buildTimeRange(),
        playlistItems: isPlaylist ? [...selectedPlaylistItems] : null,
        torrentFiles: isTorrent ? [...selectedTorrentFiles] : null,
        scheduledAt: toEpochMs(scheduleAt),
        stopAt: toEpochMs(scheduleStop),
      });

      if (omniState !== preparing) return;
      persistLastDownloadOptions();
      omniState = { kind: "idle" };
      const first = firstRun;
      markStarted();
      flashSuccess(first, options.outputDir);
    } catch (e: any) {
      const msg =
        typeof e === "string" ? e : e.message ?? $t("omnibox.error");

      if (omniState !== preparing) {
        showToast("error", translateBackendError(msg, $t));
        return;
      }
      url = currentUrl;
      omniState = {
        kind: "error",
        message: msg,
        originalUrl: currentUrl,
        platform,
      };
    }
  }

  type PreflightReport = {
    total: number;
    ready: number;
    verdict: "go" | "go_with_skips" | "stop";
    problems: { url: string; problem: string | null }[];
  };

  async function handleBatchDownload(batchUrls: string[], isCurrent: () => boolean) {
    const settings = getSettings();
    let outputDir = selectedOutputDir || settings?.download.default_output_dir || "";

    if ((settings?.download.always_ask_path && !settings?.download.auto_download_on_paste) || !outputDir) {
      const selected = await open({
        directory: true,
        title: $t("settings.download.default_output_dir"),
      });
      if (!selected || !isCurrent()) return;
      outputDir = selected;
    }

    let paraBaixar = batchUrls;
    try {
      const report = await invoke<PreflightReport>("preflight_batch", {
        urls: batchUrls,
        outputDir,
      });
      if (!isCurrent()) return;
      if (report.verdict === "stop") {
        showToast("error", $t("omnibox.preflight_stop", { total: report.total }) as string);
        return;
      }
      if (report.problems.length > 0) {
        const ruins = new Set(report.problems.map(p => p.url));
        paraBaixar = batchUrls.filter(u => !ruins.has(u));
        showToast("info", $t("omnibox.preflight_skips", {
          skipped: report.problems.length,
          total: report.total,
        }) as string);
      }
    } catch {
    }

    if (!isCurrent()) return;
    omniState = { kind: "preparing", platform: "batch" };
    const preparing = omniState;
    externalNotice = null;
    url = "";

    const results = await Promise.allSettled(
      paraBaixar.map(u => thumbnailsOnly
        ? invoke<DownloadStarted>("download_with_custom_args", {
            url: u,
            outputDir,
            customArgs: ["--skip-download", "--write-thumbnail", "--convert-thumbnails", "jpg"],
            cookieSlug: null,
          })
        : invoke<DownloadStarted>("download_from_url", {
            url: u,
            outputDir,
            downloadMode: downloadMode === "auto" ? null : downloadMode,
            quality: selectedQuality,
            formatId: null,
            referer: null,
            cookieSlug: null,
          }))
    );

    const failed = failedBatchUrls(paraBaixar, results);
    const queued = results.length - failed.length;
    if (queued) showToast("info", $t(pluralKey("omnibox.batch_queued", queued), { count: queued }));
    if (failed.length) showToast("error", $t("omnibox.batch_failed", { count: failed.length }));
    if (omniState !== preparing) return;
    const first = firstRun;
    if (queued) {
      persistLastDownloadOptions();
      markStarted();
    }
    if (failed.length) {
      patternPreview = null;
      url = failed.join(" ");
      omniState = { kind: "batch", urls: failed };
    } else {
      omniState = { kind: "idle" };
      if (queued) flashSuccess(first, outputDir);
    }
  }

  function handleRetry() {
    if (omniState.kind !== "error") return;
    url = omniState.originalUrl;
    omniState = { kind: "detecting" };
    urlInput?.focus();
    detectPlatform(url.trim());
  }

  async function handleP2pAccept() {
    const currentUrl = p2pReceiveUrl;
    const request = omniState;
    p2pReceiveCode = null;
    p2pReceiveUrl = "";

    const settings = getSettings();
    let outputDir = settings?.download.default_output_dir || "";

    if ((settings?.download.always_ask_path && !settings?.download.auto_download_on_paste) || !outputDir) {
      const selected = await open({
        directory: true,
        title: $t("settings.download.default_output_dir"),
      });
      if (!selected) return;
      outputDir = selected;
    }

    if (omniState !== request) return;
    omniState = { kind: "preparing", platform: "p2p" };
    const preparing = omniState;
    externalNotice = null;
    url = "";

    try {
      await invoke("download_from_url", {
        url: currentUrl,
        outputDir,
        downloadMode: null,
        quality: "best",
        formatId: null,
        referer: null,
        cookieSlug: null,
      });
      if (omniState !== preparing) return;
      omniState = { kind: "idle" };
      markStarted();
      flashSuccess(false, outputDir);
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("omnibox.error");
      if (omniState !== preparing) return;
      url = currentUrl;
      omniState = { kind: "error", message: msg, originalUrl: currentUrl, platform: "p2p" };
    }
  }

  function handleP2pReject() {
    p2pReceiveCode = null;
    p2pReceiveUrl = "";
  }

  async function openTorrentFile() {
    const selected = await open({
      title: $t("home.action_torrent"),
      filters: [{ name: "Torrent", extensions: ["torrent"] }],
      multiple: false,
    });
    if (selected && typeof selected === "string") {
      url = selected;
      handleInput();
    }
  }

  async function openBatchFile() {
    const selected = await open({
      title: $t("omnibox.batch_file_title"),
      filters: [{ name: "Text", extensions: ["txt"] }],
      multiple: false,
    });
    if (!selected || typeof selected !== "string") return;
    try {
      const urls = await invoke<string[]>("parse_batch_file", { path: selected });
      if (urls.length === 0) {
        showToast("info", $t("omnibox.batch_file_empty"));
        return;
      }
      if (urls.length === 1) {
        url = urls[0];
        handleInput();
        return;
      }
      url = urls.join("\n");
      omniState = { kind: "batch", urls };
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? $t("omnibox.error");
      showToast("error", msg);
    }
  }

  function handleHomeModeChange(mode: HomeInputMode) {
    if (mode === "p2p") {
      showP2pSendDialog = true;
      homeInputMode = "url";
    } else if (mode === "torrent") {
      void openTorrentFile().finally(() => {
        homeInputMode = "url";
      });
    } else if (mode === "batch") {
      void openBatchFile().finally(() => {
        homeInputMode = "url";
      });
    }
  }

  function handleDismiss() {
    clearMediaPreview();
    omniState = { kind: "idle" };
    url = "";
  }

  $effect(() => {
    if (parseHomeTarget(page.url.searchParams).panel !== "download-advanced") return;
    advancedMode = true;
    return focusWhenReady("#home-advanced-title");
  });

  function closeAdvanced() {
    advancedMode = false;
    const next = new URL(location.href);
    if (parseHomeTarget(next.searchParams).panel === null) return;
    next.searchParams.delete("panel");
    replaceState(`${next.pathname}${next.search}${next.hash}`, page.state);
  }

  function handleMore(action: MoreAction) {
    if (action === "advanced") {
      advancedMode = true;
      return;
    }
    handleHomeModeChange(action);
  }

  function handleSubmit() {
    if (omniState.kind === "detected" || omniState.kind === "batch") {
      void submitDownloads();
      return;
    }
    const trimmed = url.trim();
    if (!trimmed) return;
    if (isUrl(trimmed) && !/[\s\n]/.test(trimmed)) {
      if (debounceTimer) clearTimeout(debounceTimer);
      omniState = { kind: "detecting" };
      pendingAutoDownload = false;
      void detectPlatform(trimmed);
      return;
    }
    handleInput(true);
  }

  async function handleDroppedPaths(paths: string[]) {
    const path = paths[0];
    if (!path) return;
    const lower = path.toLowerCase();
    if (lower.endsWith(".torrent")) {
      url = path;
      handleInput();
      return;
    }
    if (lower.endsWith(".txt")) {
      try {
        const urls = await invoke<string[]>("parse_batch_file", { path });
        if (urls.length === 0) {
          showToast("info", $t("omnibox.batch_file_empty"));
        } else if (urls.length === 1) {
          url = urls[0];
          handleInput();
        } else {
          url = urls.join("\n");
          omniState = { kind: "batch", urls };
        }
      } catch (e: any) {
        showToast("error", typeof e === "string" ? e : e.message ?? $t("omnibox.error"));
      }
      return;
    }
    showToast("info", $t("home.drop_unsupported") as string);
  }

  function handleDroppedText(text: string) {
    const trimmed = text.trim();
    if (!trimmed) return;
    url = trimmed;
    handleInput(true);
    urlInput?.focus();
  }

  onMount(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    try {
      getCurrentWebview()
        .onDragDropEvent((event) => {
          const p = event.payload as { type: string; paths?: string[] };
          if (p.type === "enter") dragging = true;
          else if (p.type === "leave") dragging = false;
          else if (p.type === "drop") {
            dragging = false;
            if (p.paths && p.paths.length > 0) void handleDroppedPaths(p.paths);
          }
        })
        .then((fn) => {
          if (disposed) fn();
          else unlisten = fn;
        })
        .catch(() => {});
    } catch {
    }

    let depth = 0;
    const isTextDrag = (e: DragEvent) =>
      !!e.dataTransfer && [...e.dataTransfer.types].some((ty) => ty === "text/uri-list" || ty === "text/plain");
    const onEnter = (e: DragEvent) => {
      if (!isTextDrag(e)) return;
      depth++;
      dragging = true;
    };
    const onOver = (e: DragEvent) => {
      if (!isTextDrag(e)) return;
      e.preventDefault();
      if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    };
    const onLeave = (e: DragEvent) => {
      if (!isTextDrag(e)) return;
      depth = Math.max(0, depth - 1);
      if (depth === 0) dragging = false;
    };
    const onDrop = (e: DragEvent) => {
      if (!isTextDrag(e)) return;
      e.preventDefault();
      depth = 0;
      dragging = false;
      const text = e.dataTransfer?.getData("text/uri-list") || e.dataTransfer?.getData("text/plain") || "";
      handleDroppedText(text.split("\n").filter((l) => !l.startsWith("#")).join("\n"));
    };
    window.addEventListener("dragenter", onEnter);
    window.addEventListener("dragover", onOver);
    window.addEventListener("dragleave", onLeave);
    window.addEventListener("drop", onDrop);
    return () => {
      disposed = true;
      unlisten?.();
      window.removeEventListener("dragenter", onEnter);
      window.removeEventListener("dragover", onOver);
      window.removeEventListener("dragleave", onLeave);
      window.removeEventListener("drop", onDrop);
    };
  });

  let homeArt = $derived.by((): HomeArt | null => {
    if (advancedMode) return null;
    if (success) return "success";
    switch (omniState.kind) {
      case "detecting":
      case "preparing":
      case "searching":
      case "search-results": return "analyzing";
      case "error": return "error";
      case "unsupported":
      case "search-empty": return "unsupported";
      default: return "idle";
    }
  });
  let heroSize = $derived(omniState.kind === "idle" && !success ? 120 : 84);
  let busy = $derived(omniState.kind === "detecting" || omniState.kind === "searching" || omniState.kind === "preparing");
  let busyLabel = $derived(
    omniState.kind === "detecting" ? ($t("omnibox.checking") as string)
    : omniState.kind === "searching" ? ($t("omnibox.searching") as string)
    : omniState.kind === "preparing" ? ($t(firstRun ? "omnibox.preparing_first" : "omnibox.preparing") as string)
    : ""
  );
  let errorKind = $derived<ErrorKind>(omniState.kind === "error" ? classifyError(omniState.message) : "generic");

  function errorAction(kind: ErrorKind) {
    if (kind === "login" || kind === "age") goto("/settings?tab=cookies");
    else if (kind === "ffmpeg" || kind === "ffmpeg_missing") goto("/settings?tab=advanced&section=dependencies");
    else if (kind === "folder") goto("/settings?tab=downloads");
    else if (kind === "worker_files") goto("/settings?tab=advanced&section=dependencies");
    else if (kind === "unsupported") openSupportedSites();
    else if (kind === "removed" || kind === "worker_platform" || kind === "worker_missing") { handleDismiss(); urlInput?.focus(); }
  }

  function openInGlobalDownloader() {
    const value = url.trim();
    goto(value ? `/global?url=${encodeURIComponent(value)}` : "/global");
  }

  async function copyErrorDetails(message: string) {
    try {
      await navigator.clipboard.writeText(message);
      errorCopied = true;
      clearTimeout(errorCopyTimer);
      errorCopyTimer = setTimeout(() => { errorCopied = false; }, 1600);
    } catch {}
  }

  function downloadLabel(info: PlatformInfo): string {
    if (wantsList(info) && playlistEntries.length > 0) {
      const n = selectedPlaylistItems.size;
      return $t(pluralKey("omnibox.download_playlist", n), { count: n }) as string;
    }
    if (torrentEntries.length > 0) {
      const n = selectedTorrentFiles.size;
      return $t(pluralKey("omnibox.download_files", n), { count: n }) as string;
    }
    if (downloadMode === "audio" || info.content_type === "audio") return $t("omnibox.download_audio") as string;
    if (info.content_type === "image" || info.content_type === "post") return $t("omnibox.download_image") as string;
    if (info.content_type === "video" || info.content_type === "reel" || info.content_type === "short" || info.content_type === "clip") return $t("omnibox.download_video") as string;
    return $t("omnibox.download") as string;
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div class="home" class:home--advanced={advancedMode} class:home--playlist={omniState.kind === "detected" && omniState.info.content_type === "playlist"} role="region" aria-label={$t("home.inspector_title") as string} tabindex="0" onkeydown={scrollHomeByPage}>
  <div class="home-backdrop" aria-hidden="true"></div>
  <h1 class="sr-only">{$t("home.sr_title")}</h1>

  {#if advancedMode}
    <div class="home-column home-column--wide">
      <div class="adv-head">
        <button type="button" class="back-link" onclick={closeAdvanced}>
          <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M15 18l-6-6 6-6" /></svg>
          {$t("home.action_simple")}
        </button>
        <h2 class="adv-title" id="home-advanced-title" tabindex="-1">{$t("home.adv_title")}</h2>
      </div>
      <OmniboxAdvanced />
    </div>
  {:else}
    <div class="home-column">
      {#if homeArt}
        <div class="home-art">
          <HomeHero
            art={homeArt}
            size={heroSize}
            celebrate={!!success?.first}
            interactive={omniState.kind === "idle" && !success}
            label={$t("home.loop_tip_label") as string}
            onclick={cycleLoopTip}
          />
        </div>
      {/if}

      {#if externalNotice}
        <div class="external-card">
          <span class="external-title">{$t('omnibox.external_url_ready')}</span>
          <span class="external-url" dir="ltr">{externalNotice.url}</span>
          <button class="dismiss-btn" onclick={() => { externalNotice = null; }} aria-label={$t('common.close')}>
            <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M18 6L6 18M6 6l12 12" /></svg>
          </button>
        </div>
      {/if}

      <HomeUrlBar
        bind:url
        bind:inputEl={urlInput}
        {busy}
        {busyLabel}
        showSubmit={omniState.kind === "idle"}
        onInput={(pasted) => handleInput(false, pasted)}
        onSubmit={handleSubmit}
        onMore={handleMore}
      />

      {#if !detectedCourseId}
        <ConnectorHint {url} />
      {/if}

      {#if omniState.kind === "detected" && !detectedCourseId}
        <p class="detected-chip">
          {platformDisplayName(omniState.info.platform)}
          {#if omniState.info.content_type && getContentTypeLabel(omniState.info.content_type) !== $t("omnibox.content_type.unknown")}
            <span class="feedback-sep" aria-hidden="true">&middot;</span>
            {getContentTypeLabel(omniState.info.content_type)}
          {/if}
        </p>
      {/if}

      {#if success}
        {@const folder = success.folder}
        <div
          class="state-line state-line--success"
          role="status"
          onfocusin={() => { successFocused = true; }}
          onfocusout={() => { successFocused = false; }}
        >
          <strong title={folder}>
            {success.milestone
              ? $t("home.first_milestone_title")
              : success.first
                ? $t("home.success_first")
                : folder
                  ? $t("home.success_folder", { folder: folder.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? folder })
                  : $t("home.success_title")}
          </strong>
          <a bind:this={successLink} href="/downloads" class="quiet-link">{$t("home.success_open")}</a>
          {#if folder}
            <button type="button" class="quiet-link" onclick={() => invoke("open_path_default", { path: folder }).catch(() => {})}>{$t("home.success_show_folder")}</button>
          {/if}
        </div>
      {:else if omniState.kind === "idle"}
        {#if loopTipText}
          <p class="loop-tip" role="status">{loopTipText}</p>
        {/if}

        <a href="/global" class="courses-entry">
          <span class="courses-entry-icon" aria-hidden="true">
            <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round">
              <path d="M2.5 7 10 3.5 17.5 7 10 10.5 2.5 7z" />
              <path d="M5.5 8.5v5c0 1.4 2 2.5 4.5 2.5s4.5-1.1 4.5-2.5v-5" />
            </svg>
          </span>
          <span class="courses-entry-copy">
            <span class="courses-entry-title">{$t("home.courses_btn_title")}</span>
            <span class="courses-entry-sub">{$t("home.courses_btn_sub")}</span>
          </span>
          <span class="courses-entry-cta" aria-hidden="true">
            <span>{$t("home.courses_btn_action")}</span>
            <svg class="courses-entry-arrow" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <path d="M3.5 8h9M9 4.5 12.5 8 9 11.5" />
            </svg>
          </span>
        </a>

        {#if clipboardUrl || firstRun || dlStats.totalDownloads === 0}
          <div class="starter-chips" aria-label={$t("home.starter_label") as string}>
            {#if clipboardUrl}
              <button type="button" class="starter-chip starter-chip--accent" onclick={() => clipboardUrl && applyStarterUrl(clipboardUrl)}>
                <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <rect x="5" y="2.5" width="6" height="2.5" rx="1" />
                  <path d="M5 4H3.8A1.3 1.3 0 0 0 2.5 5.3v7.9a1.3 1.3 0 0 0 1.3 1.3h8.4a1.3 1.3 0 0 0 1.3-1.3V5.3A1.3 1.3 0 0 0 12.2 4H11" />
                </svg>
                <span>{$t("home.chip_clipboard")}</span>
              </button>
            {/if}
            {#if firstRun || dlStats.totalDownloads === 0}
              <button type="button" class="starter-chip" onclick={() => applyStarterUrl(SPEED_TEST_URL)}>
                <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M8 2.5v7.5M5 7l3 3 3-3M3 13h10" />
                </svg>
                <span>{$t("home.chip_try_speed")}</span>
              </button>
            {/if}
          </div>
        {/if}

        {#if firstRun}
          {@const sites = splitLink($t("home.first_sites", { count: (1000).toLocaleString() + "+" }) as string)}
          {@const terms = splitLink($t("home.first_terms") as string)}
          <div class="first-run">
            <p>{sites.before}<button type="button" class="inline-link" onclick={openSupportedSites}>{sites.link}</button>{sites.after}</p>
            <p class="first-terms">{terms.before}<a href="/community/terms" class="inline-link">{terms.link}</a>{terms.after}</p>
          </div>
        {:else if dlStats.totalDownloads > 0}
          <a href="/downloads" class="stats-line">
            {$t("home.saved_line", {
              files: $t(pluralKey("home.saved_count", dlStats.totalDownloads), { count: dlStats.totalDownloads.toLocaleString() }) as string,
              size: formatBytes(dlStats.totalBytes),
            })}
          </a>
        {/if}
        {@const mcpHint = splitLink($t("home.mcp_hint") as string)}
        <p class="mcp-hint">{mcpHint.before}<a href="/settings?tab=ai&section=connect" class="inline-link">{mcpHint.link}</a>{mcpHint.after}</p>

        {#if setupPillVisible}
          <div class="setup-pill" role="status">
            <a href="/settings?tab=integrations&section=extension" class="setup-pill-link">
              <span class="setup-pill-progress">{$t("home.setup_pill_step")}</span>
              <span class="setup-pill-text">{$t("home.setup_pill_extension")}</span>
              <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 3.5 10.5 8 6 12.5" /></svg>
            </a>
            <button type="button" class="dismiss-btn" onclick={dismissSetupPill} aria-label={$t("common.close") as string}>
              <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" /></svg>
            </button>
          </div>
        {/if}
      {:else if omniState.kind === "batch"}
        <div class="batch-panel">
          <p class="state-line">{$t(pluralKey("omnibox.batch_detected", omniState.urls.length), { count: omniState.urls.length })}</p>
          {#if patternPreview}
            <p class="pattern-preview" dir="ltr">
              <span>{patternPreview.first}</span>
              <span>…</span>
              <span>{patternPreview.last}</span>
            </p>
          {/if}
          {#if !thumbnailsOnly}
            <DownloadModeSelector bind:downloadMode onChange={() => { downloadModeExplicit = true; }} />
          {/if}
          <label class="batch-thumbnails">
            <input type="checkbox" bind:checked={thumbnailsOnly} />
            <span>{$t("omnibox.batch_thumbnails_only")}</span>
          </label>
          <button bind:this={retryButton} class="download-primary-btn" aria-disabled={submitting || undefined} onclick={submitDownloads}>
            {omniState.urls.length === 1 ? $t("omnibox.retry") : $t("omnibox.batch_download_all", { count: omniState.urls.length })}
          </button>
        </div>
      {:else if omniState.kind === "search-results"}
        <p class="state-line">{$t("omnibox.search_results", { query: url.trim() })}</p>
        <SearchResults results={omniState.results} onSelect={selectSearchResult} />
      {:else if omniState.kind === "search-empty"}
        <div class="state-block" role="status">
          <p class="state-title">{$t("omnibox.search_empty", { query: url.trim() })}</p>
          <p class="state-body">{$t("omnibox.search_empty_hint")}</p>
        </div>
      {:else if omniState.kind === "unsupported"}
        <div class="state-block" role="status">
          <p class="state-title">{$t(omniState.instagramHint ?? "omnibox.unsupported")}</p>
          <div class="error-actions">
            {#if !omniState.instagramHint}
              <button type="button" class="download-primary-btn download-primary-btn--auto" onclick={openInGlobalDownloader}>{$t("omnibox.try_builtin_browser")}</button>
            {/if}
            <button type="button" class="secondary-btn" onclick={openSupportedSites}>{$t("omnibox.see_all")}</button>
          </div>
        </div>
      {:else if omniState.kind === "error"}
        {@const kind = errorKind}
        {@const site = kind === "login" || kind === "age" ? guideSite(url.trim()) : null}
        {@const action = site ? "" : ($t(`omnibox.err.${kind}.action`) as string)}
        <div class="error-card" role="alert">
          <p class="state-title">{$t(`omnibox.err.${kind}.title`)}</p>
          {#if site}
            <LoginGuide {site} onBrowser={openInGlobalDownloader} />
          {:else}
            <p class="state-body">{$t(`omnibox.err.${kind}.body`)}</p>
          {/if}
          <div class="error-actions">
            {#if action}
              <button type="button" class="download-primary-btn download-primary-btn--auto" onclick={() => errorAction(kind)}>{action}</button>
              <button bind:this={retryButton} type="button" class="secondary-btn" onclick={handleRetry}>{$t("omnibox.retry")}</button>
              {#if browserMayHelp(kind)}
                <button type="button" class="secondary-btn" onclick={openInGlobalDownloader}>{$t("omnibox.try_builtin_browser")}</button>
              {/if}
            {:else}
              <button bind:this={retryButton} type="button" class="download-primary-btn download-primary-btn--auto" onclick={handleRetry}>{$t("omnibox.retry")}</button>
              {#if browserMayHelp(kind) && !site}
                <button type="button" class="secondary-btn" onclick={openInGlobalDownloader}>{$t("omnibox.try_builtin_browser")}</button>
              {/if}
            {/if}
          </div>
          <details class="error-details">
            <summary>{$t("omnibox.error_details")}</summary>
            <div class="error-raw">
              <code dir="ltr">{omniState.message}</code>
              <button type="button" class="quiet-link" onclick={() => omniState.kind === "error" && copyErrorDetails(omniState.message)}>
                {errorCopied ? $t("omnibox.error_copied") : $t("omnibox.error_copy")}
              </button>
            </div>
          </details>
        </div>
      {/if}

      <HomeInspector open={omniState.kind === "detected"} title={$t('home.inspector_title')}>
        {#if omniState.kind === "detected"}
        {#if detectedCourseId}
          <div class="course-handoff" style:--course-brand={detectedCourseVisual?.color ?? "var(--accent)"}>
            <div class="course-handoff-head">
              <PlatformLogo id={detectedCourseId} name={detectedCourseName} size={44} rounded="lg" />
              <div class="course-handoff-copy">
                <div class="course-handoff-badges">
                  <span class="course-platform-name">{detectedCourseName}</span>
                  <span class="course-pill">{$t("home.course_badge")}</span>
                </div>
                <p class="course-handoff-status">
                  {#if courseLoading}
                    {$t("common.loading")}
                  {:else if courseHelperId}
                    {$t("home.course_status_install", { name: detectedCourseName })}
                  {:else if courseByHand}
                    {$t("home.course_status_by_hand", { name: detectedCourseName })}
                  {:else if courseSession?.signed_in}
                    {$t("home.course_status_signed_in", { name: detectedCourseName })}
                  {:else}
                    {$t("home.course_status_ready")}
                  {/if}
                </p>
              </div>
            </div>
            <div class="course-handoff-actions">
              <button
                type="button"
                class="download-primary-btn"
                disabled={downloadBlocked}
                aria-disabled={submitting || undefined}
                onclick={submitDownloads}
              >
                {#if submitting}<span class="feedback-spinner" aria-hidden="true"></span>{/if}
                {submitting ? $t("home.course_opening") : courseByHand ? $t("home.course_open_by_hand") : $t("home.course_open_cta")}
              </button>
              {#if detectedCourseLibraryUrl}
                <a
                  href={`/global?url=${encodeURIComponent(detectedCourseLibraryUrl)}&auto=1`}
                  class="secondary-btn course-secondary-link"
                >
                  {$t("home.course_browse_library", { name: detectedCourseName })}
                </a>
              {/if}
            </div>
          </div>
        {:else}
        <MediaPreview bind:mediaPreview bind:imageLoading={previewImageLoading} />
        {#if omniState.info.content_type === "playlist" && videoOrList}
          <VideoOrListChoice choice={listChoice} isMix={videoOrList.isMix} onChoose={chooseVideoOrList} />
        {/if}
        {#if wantsList(omniState.info)}
          <div class="playlist-picker">
            <div class="playlist-head">
              <span class="playlist-count">
                {$t('omnibox.playlist_selected', { selected: selectedPlaylistItems.size, total: playlistEntries.length })}
              </span>
              {#if !playlistLoading && playlistEntries.length > 0}
                <div class="playlist-bulk">
                  <button type="button" class="playlist-link" onclick={selectAllPlaylist}>{$t('omnibox.playlist_all')}</button>
                  <button type="button" class="playlist-link" onclick={selectNonePlaylist}>{$t('omnibox.playlist_none')}</button>
                </div>
              {/if}
            </div>
            {#if playlistLoading}
              <div class="playlist-status"><span class="feedback-spinner"></span> {$t('omnibox.playlist_loading')}</div>
            {:else if playlistEntries.length === 0}
              <div class="playlist-status" role="status">
                <span>{$t('omnibox.playlist_empty')}</span>
                <button type="button" class="playlist-link" onclick={() => loadPlaylistEntries(url.trim())}>{$t('omnibox.retry')}</button>
              </div>
            {:else}
              <ul class="playlist-list">
                {#each playlistEntries as entry (entry.index)}
                  <li>
                    <label class="playlist-item">
                      <input type="checkbox" checked={selectedPlaylistItems.has(entry.index)} onchange={() => togglePlaylistItem(entry.index)} />
                      <span class="playlist-idx" dir="ltr">{entry.index}.</span>
                      <span class="playlist-title" dir="auto">{entry.title}</span>
                      {#if entry.archived}<span class="playlist-archived">{$t('omnibox.playlist_archived')}</span>{/if}
                    </label>
                  </li>
                {/each}
              </ul>
            {/if}
          </div>
        {/if}
        {#if torrentLoading || torrentEntries.length > 0}
          <div class="playlist-picker">
            {#if torrentLoading}
              <div class="playlist-status"><span class="feedback-spinner"></span> {$t('omnibox.torrent_loading')}</div>
            {:else}
              <FileTreePicker
                entries={torrentEntries}
                selected={selectedTorrentFiles}
                onChange={(next) => { selectedTorrentFiles = next; }}
              />
            {/if}
          </div>
        {/if}
        {#if torrentError && !torrentLoading && torrentEntries.length === 0}
          <div class="playlist-picker">
            <div class="playlist-status" role="alert">{$t("omnibox.torrent_list_failed", { error: torrentError })}</div>
          </div>
        {/if}
        {#if isZipUrl(url)}
          <div class="playlist-picker">
            {#if zipEntries.length === 0}
              <button type="button" class="secondary-btn" disabled={zipLoading} onclick={inspectRemoteZip}>
                {zipLoading ? $t("common.loading") : $t("omnibox.remote_zip_inspect")}
              </button>
            {:else}
              <FileTreePicker
                entries={zipEntries}
                selected={selectedZipFiles}
                onChange={(next) => { selectedZipFiles = next; }}
              />
              <button type="button" class="secondary-btn" disabled={zipExtracting || selectedZipFiles.size === 0} onclick={extractSelectedZip}>
                {zipExtracting
                  ? $t("common.loading")
                  : $t("omnibox.remote_zip_extract", { count: selectedZipFiles.size, total: formatBytes(zipTotalBytes) })}
              </button>
            {/if}
          </div>
        {/if}
        {#if omniState.info.platform === "direct_file" && isDirectClipUrl(url)}
          <div class="playlist-picker">
            {#if !remoteClipProbe}
              <button type="button" class="secondary-btn" disabled={remoteClipLoading} onclick={probeRemoteClip}>
                {remoteClipLoading ? $t("common.loading") : $t("omnibox.remote_clip_probe")}
              </button>
            {:else}
              <div class="remote-clip-row">
                <span class="playlist-count" dir="ltr">
                  {remoteClipProbe.format.toUpperCase()} · {Math.round(remoteClipProbe.duration_seconds)}s · {formatBytes(remoteClipProbe.total_bytes)}
                </span>
                <div class="timerange-inputs" dir="ltr">
                  <input class="timerange-input" type="number" min="0" step="1" bind:value={remoteClipStart} aria-label={$t("omnibox.timerange_start") as string} />
                  <span class="timerange-sep" aria-hidden="true">—</span>
                  <input class="timerange-input" type="number" min="1" step="1" bind:value={remoteClipEnd} aria-label={$t("omnibox.timerange_end") as string} />
                </div>
                <button type="button" class="secondary-btn" disabled={remoteClipBusy} onclick={downloadRemoteClip}>
                  {remoteClipBusy ? $t("common.loading") : $t("omnibox.remote_clip_download")}
                </button>
              </div>
            {/if}
          </div>
        {/if}
        {#if cookieHint}
          <p class="cookie-hint" class:expired={cookieHint === "expired"} role="status">
            <span>{cookieHint === "expired" ? $t("omnibox.cookie_hint_expired") : $t("omnibox.cookie_hint_stale")}</span>
            <button type="button" class="cookie-hint-link" onclick={() => goto("/settings?tab=cookies")}>{$t("omnibox.cookie_hint_action")}</button>
          </p>
        {/if}
          {#if omniState.info.platform === "bilibili"}
            <BilibiliPreviewExtras {url} accountSlug={selectedCookieSlug && selectedCookieSlug !== "_anonymous" ? selectedCookieSlug : null} />
          {/if}
          <button class="download-primary-btn" disabled={downloadBlocked} aria-disabled={submitting || undefined} onclick={submitDownloads}>{downloadLabel(omniState.info)}</button>
          {#if omniState.info.platform !== "direct_file" && omniState.info.platform !== "p2p"}
            <details class="options-panel">
              <summary class="options-toggle">{$t('omnibox.options')}</summary>
              <div class="options-content">
                <DownloadModeSelector bind:downloadMode onChange={onModeChange} />
                <QualityPicker
                  {selectedQuality}
                  {selectedFormatId}
                  audioOnly={downloadMode === "audio"}
                  {availableHeights}
                  {hasAudioOnly}
                  onSelect={selectQuality}
                />
                <OutputLocationPicker bind:selectedOutputDir />
                {#if cookieAccounts.length > 1}
                  <CookieAccountPicker accounts={cookieAccounts} bind:selectedSlug={selectedCookieSlug} />
                {/if}
                <details class="options-panel">
                  <summary class="options-toggle">{$t('omnibox.advanced')}</summary>
                  <div class="options-content">
                    {#if omniState.info.platform === "vimeo" || omniState.info.platform === "generic"}
                      <div class="referer-input-wrapper">
                        <label class="referer-label" for="referer-input">{$t('omnibox.referer_label')}</label>
                        <input id="referer-input" dir="ltr" class="referer-input" type="text" placeholder={$t('omnibox.referer_placeholder')} bind:value={referer} spellcheck="false" />
                      </div>
                    {/if}
                    {#if omniState.info.content_type !== "playlist"}
                      <div class="timerange-wrapper">
                        <span class="timerange-label">{$t('omnibox.timerange_label')}</span>
                        <div class="timerange-inputs" dir="ltr">
                          <input class="timerange-input" type="text" placeholder={$t('omnibox.timerange_start')} bind:value={clipStart} spellcheck="false" inputmode="numeric" aria-label={$t('omnibox.timerange_start') as string} />
                          <span class="timerange-sep" aria-hidden="true">—</span>
                          <input class="timerange-input" type="text" placeholder={$t('omnibox.timerange_end')} bind:value={clipEnd} spellcheck="false" inputmode="numeric" aria-label={$t('omnibox.timerange_end') as string} />
                        </div>
                        <span class="timerange-hint">{$t('omnibox.timerange_hint')}</span>
                      </div>
                    {/if}
                    <div class="timerange-wrapper">
                      <span class="timerange-label">{$t('omnibox.schedule_label')}</span>
                      <div class="schedule-presets">
                        <button type="button" class="schedule-preset" onclick={() => setSchedulePreset('1h')}>{$t('omnibox.schedule_1h')}</button>
                        <button type="button" class="schedule-preset" onclick={() => setSchedulePreset('tonight')}>{$t('omnibox.schedule_tonight')}</button>
                        <button type="button" class="schedule-preset" onclick={() => setSchedulePreset('1d')}>{$t('omnibox.schedule_1d')}</button>
                        {#if scheduleAt || scheduleStop}
                          <button type="button" class="schedule-preset" onclick={() => { scheduleAt = ""; scheduleStop = ""; }}>{$t('omnibox.schedule_clear')}</button>
                        {/if}
                      </div>
                      <div class="timerange-inputs schedule-row" dir="ltr">
                        <input class="timerange-input schedule-date" type="date" value={schedulePart(scheduleAt, "date")} oninput={(e) => { scheduleAt = withSchedulePart(scheduleAt, "date", e.currentTarget.value); }} aria-label={$t('omnibox.schedule_start') as string} />
                        <input class="timerange-input schedule-time" type="time" step="60" value={schedulePart(scheduleAt, "time")} oninput={(e) => { scheduleAt = withSchedulePart(scheduleAt, "time", e.currentTarget.value); }} aria-label={$t('omnibox.schedule_start') as string} />
                        <span class="timerange-sep" aria-hidden="true">—</span>
                        <input class="timerange-input schedule-date" type="date" value={schedulePart(scheduleStop, "date")} oninput={(e) => { scheduleStop = withSchedulePart(scheduleStop, "date", e.currentTarget.value); }} aria-label={$t('omnibox.schedule_stop') as string} />
                        <input class="timerange-input schedule-time" type="time" step="60" value={schedulePart(scheduleStop, "time")} oninput={(e) => { scheduleStop = withSchedulePart(scheduleStop, "time", e.currentTarget.value); }} aria-label={$t('omnibox.schedule_stop') as string} />
                      </div>
                      <span class="timerange-hint">{$t('omnibox.schedule_hint')}</span>
                    </div>
                    <FormatSelector
                      platform={omniState.info.platform}
                      isPlaylist={wantsList(omniState.info)}
                      {downloadMode}
                      {selectedQuality}
                      bind:customFormatsOpen
                      {mergeAudio}
                      bind:formats
                      bind:selectedFormatId
                      bind:selectedAudioLanguage
                      {loadingFormats}
                      {formatError}
                      onLoadFormats={loadFormats}
                      onSelectFormat={selectFormat}
                      onClearFormat={clearFormatSelection}
                      onPresetBest={presetBest}
                      onPresetMusic={() => selectQuality("audio")}
                    />
                  </div>
                </details>
              </div>
            </details>
          {/if}
        {/if}
        {/if}
      </HomeInspector>
    </div>
  {/if}

  <HomeDropOverlay visible={dragging} />

  {#if showP2pSendDialog}
    <P2pSendDialog onClose={() => { showP2pSendDialog = false; }} />
  {/if}

  {#if p2pReceiveCode}
    <P2pReceiveDialog
      code={p2pReceiveCode}
      onAccept={handleP2pAccept}
      onReject={handleP2pReject}
    />
  {/if}

</div>

<style>
  .feedback-sep {
    opacity: 0.5;
    margin: 0 2px;
  }

  .feedback-spinner {
    width: 14px;
    height: 14px;
    border: 2px solid var(--fill-3);
    border-top-color: var(--text-muted);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  .download-primary-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    background: var(--cta);
    color: var(--on-cta);
    font-size: var(--text-md);
    font-weight: 600;
    letter-spacing: var(--track-snug);
    height: 40px;
    padding: 0 var(--space-4);
    border-radius: var(--radius-md);
    border: none;
    cursor: pointer;
    width: 100%;
    box-shadow: inset 0 0 0 var(--hairline) color-mix(in srgb, var(--on-cta) 12%, transparent);
    transition: background var(--duration-fast) var(--ease-out), transform var(--duration-fast) var(--ease-out);
  }

  @media (hover: hover) {
    .download-primary-btn:hover:not(:disabled, [aria-disabled="true"]) {
      background: var(--cta-hover);
    }
  }

  .download-primary-btn:active:not(:disabled, [aria-disabled="true"]) {
    background: var(--cta-press);
    transform: scale(0.99);
  }

  .download-primary-btn:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .download-primary-btn:disabled,
  .download-primary-btn[aria-disabled="true"] {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .playlist-picker {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    background: var(--surface-mut);
    border-radius: var(--radius-md);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
  }

  .playlist-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .playlist-count {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }

  .playlist-bulk {
    display: flex;
    gap: var(--space-3);
  }

  .playlist-link {
    background: none;
    border: none;
    padding: 0;
    font: inherit;
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--accent-hi);
    cursor: pointer;
  }

  .playlist-link:hover {
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .playlist-status {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--text-sm);
    color: var(--text-dim);
  }

  .playlist-list {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 220px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
  }

  .playlist-item {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-height: 28px;
    padding: 3px var(--space-1);
    border-radius: var(--radius-xs);
    cursor: pointer;
    font-size: var(--text-base);
    color: var(--text);
  }

  .playlist-item:hover {
    background: var(--fill-1);
  }

  .playlist-idx {
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
    font-size: var(--text-sm);
  }

  .playlist-archived {
    flex-shrink: 0;
    color: var(--text-muted);
    font-size: var(--text-xs);
  }

  .playlist-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .options-panel {
    width: 100%;
  }

  .options-toggle {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-muted);
    cursor: pointer;
    list-style: none;
    padding: var(--space-1) 0;
    user-select: none;
  }

  .options-toggle::-webkit-details-marker {
    display: none;
  }

  .options-toggle::marker {
    content: "";
  }

  .options-toggle::before {
    content: "";
    width: 9px;
    height: 9px;
    background: currentColor;
    clip-path: polygon(30% 10%, 75% 50%, 30% 90%, 22% 82%, 58% 50%, 22% 18%);
    transition: transform var(--duration-fast) var(--ease-out);
    opacity: 0.7;
  }

  .options-panel[open] > .options-toggle::before {
    transform: rotate(90deg);
  }

  @media (hover: hover) {
    .options-toggle:hover {
      color: var(--text);
    }
  }

  .options-content {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding: var(--space-3) 0 var(--space-1);
    width: 100%;
  }

  .referer-input-wrapper,
  .timerange-wrapper {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .referer-label,
  .timerange-label {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-dim);
  }

  .referer-input,
  .timerange-input {
    height: var(--control-h);
    padding: 0 var(--space-2);
    font-size: var(--text-base);
    background: var(--control-bg);
    border: none;
    border-radius: var(--radius-sm);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
    color: var(--text);
    transition: box-shadow var(--duration-fast) var(--ease-out);
  }

  .referer-input::placeholder,
  .timerange-input::placeholder {
    color: var(--text-dim);
  }

  .referer-input:focus-visible,
  .timerange-input:focus-visible {
    outline: none;
    box-shadow:
      inset 0 0 0 var(--hairline) var(--accent),
      0 0 0 3px var(--accent-soft);
  }

  .timerange-inputs {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .timerange-input {
    width: 96px;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }

  .timerange-sep {
    color: var(--text-dim);
  }

  .timerange-hint {
    font-size: var(--text-xs);
    color: var(--text-dim);
  }

  .schedule-presets {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-bottom: 2px;
  }

  .schedule-preset {
    height: 24px;
    padding: 0 var(--space-3);
    font-size: var(--text-sm);
    font-weight: 500;
    background: var(--fill-1);
    border: none;
    border-radius: var(--radius-full);
    color: var(--text-muted);
    cursor: pointer;
    transition: background var(--duration-fast) var(--ease-out), color var(--duration-fast) var(--ease-out);
  }

  .schedule-preset:hover {
    background: var(--fill-2);
    color: var(--text);
  }

  .schedule-row {
    flex-wrap: wrap;
  }

  .schedule-date {
    width: auto;
    flex: 1 1 auto;
    min-width: 8.6em;
  }

  .schedule-time {
    width: auto;
    flex: 0 1 auto;
    min-width: 5.4em;
  }

  .cookie-hint {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    font-size: var(--text-sm);
    color: var(--warning);
  }
  .cookie-hint.expired {
    color: var(--error);
  }
  .cookie-hint-link {
    background: none;
    border: 0;
    padding: 0;
    font: inherit;
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--accent-hi);
    cursor: pointer;
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .dismiss-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    background: transparent;
    border: none;
    border-radius: var(--radius-full);
    cursor: pointer;
    color: var(--text-dim);
    padding: 0;
  }

  .dismiss-btn:hover {
    background: var(--fill-2);
    color: var(--text);
  }

  .home {
    position: relative;
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    outline: none;
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: clamp(28px, 17vh, 190px) 20px 48px;
    isolation: isolate;
  }

  .home--advanced {
    padding-top: clamp(24px, 6vh, 64px);
  }

  .home--playlist {
    padding-top: clamp(12px, 4vh, 40px);
  }

  @media (max-height: 800px) {
    .home--playlist .home-art {
      display: none;
    }

    .home--playlist .playlist-list {
      max-height: clamp(84px, 100vh - 450px, 220px);
    }
  }

  .home-backdrop {
    position: absolute;
    inset: 0;
    z-index: -1;
    pointer-events: none;
    overflow: hidden;
  }

  .home-backdrop::before {
    content: "";
    position: absolute;
    left: 50%;
    top: clamp(28px, 17vh, 190px);
    width: min(820px, 110%);
    aspect-ratio: 1.5;
    transform: translate(-50%, -38%);
    border-radius: 50%;
    background: radial-gradient(closest-side, color-mix(in srgb, var(--accent) 17%, transparent), transparent 72%);
  }

  .home-backdrop::after {
    content: "";
    position: absolute;
    inset: 0;
    background-image: radial-gradient(color-mix(in srgb, var(--text) 9%, transparent) 1px, transparent 1.2px);
    background-size: 22px 22px;
    -webkit-mask-image: radial-gradient(ellipse 55% 42% at 50% 30%, black 20%, transparent 75%);
    mask-image: radial-gradient(ellipse 55% 42% at 50% 30%, black 20%, transparent 75%);
  }

  :global([data-design="paper-ink"]) .home-backdrop {
    display: none;
  }

  .home-column {
    width: 100%;
    max-width: 620px;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 14px;
    animation: blur-fade 320ms var(--ease-out);
  }

  .home-column--wide {
    max-width: 680px;
  }

  .home-art {
    display: flex;
    justify-content: center;
    align-items: flex-end;
    height: 120px;
    margin-block-end: 4px;
  }

  .loop-tip {
    margin: 0;
    text-align: center;
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .courses-entry {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    width: 100%;
    min-height: 54px;
    padding-block: 10px;
    padding-inline: 12px 14px;
    border-radius: var(--radius-lg);
    background: color-mix(in srgb, var(--accent-soft) 55%, var(--surface));
    border: var(--hairline, 1px) solid color-mix(in srgb, var(--accent) 30%, var(--content-border));
    color: var(--text);
    text-decoration: none;
    box-sizing: border-box;
    transition:
      background var(--duration-fast) var(--ease-out),
      border-color var(--duration-fast) var(--ease-out),
      transform var(--duration-fast) var(--ease-out);
  }

  @media (hover: hover) {
    .courses-entry:hover {
      background: color-mix(in srgb, var(--accent-soft) 80%, var(--surface));
      border-color: color-mix(in srgb, var(--accent) 52%, var(--content-border));
    }

    .courses-entry:hover .courses-entry-cta {
      background: var(--cta);
      color: var(--on-cta);
      border-color: var(--cta);
    }

    .courses-entry:hover .courses-entry-arrow {
      transform: translateX(2px);
    }

    :global([dir="rtl"]) .courses-entry:hover .courses-entry-arrow {
      transform: scaleX(-1) translateX(2px);
    }
  }

  .courses-entry:active {
    transform: scale(var(--btn-press-scale, 0.99));
  }

  .courses-entry:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .courses-entry-icon {
    width: 36px;
    height: 36px;
    border-radius: var(--radius-md);
    background: var(--accent-soft);
    color: var(--accent-text, var(--accent));
    border: var(--hairline, 1px) solid color-mix(in srgb, var(--accent) 26%, transparent);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }

  .courses-entry-copy {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    text-align: start;
  }

  .courses-entry-title {
    font-family: var(--font-display);
    font-size: var(--text-base);
    font-weight: var(--display-weight, 600);
    line-height: 1.25;
    color: var(--text);
  }

  .courses-entry-sub {
    font-size: var(--text-xs);
    color: var(--text-muted);
    line-height: 1.35;
    overflow-wrap: anywhere;
  }

  .courses-entry-cta {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding-inline: 11px 9px;
    border-radius: var(--btn-radius, var(--radius-md));
    background: var(--pane-bg, var(--bg));
    color: var(--text);
    border: var(--hairline, 1px) solid var(--content-border);
    font-size: var(--text-xs);
    font-weight: 600;
    flex-shrink: 0;
    transition:
      background var(--duration-fast) var(--ease-out),
      color var(--duration-fast) var(--ease-out),
      border-color var(--duration-fast) var(--ease-out);
  }

  .courses-entry-arrow {
    transition: transform var(--duration-fast) var(--ease-out);
  }

  :global([dir="rtl"]) .courses-entry-arrow {
    transform: scaleX(-1);
  }

  @media (prefers-reduced-motion: reduce) {
    .courses-entry,
    .courses-entry-cta,
    .courses-entry-arrow {
      transition: none;
    }

    .courses-entry:active,
    .courses-entry:hover .courses-entry-arrow {
      transform: none;
    }

    :global([dir="rtl"]) .courses-entry:hover .courses-entry-arrow {
      transform: scaleX(-1);
    }
  }

  .starter-chips {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-2);
  }

  .starter-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding-inline: 12px;
    border-radius: var(--radius-full);
    border: var(--hairline, 1px) solid var(--content-border);
    background: var(--surface);
    color: var(--text-muted);
    font: inherit;
    font-size: var(--text-xs);
    font-weight: 500;
    text-decoration: none;
    cursor: pointer;
    transition: background var(--duration-fast) var(--ease-out), color var(--duration-fast) var(--ease-out), border-color var(--duration-fast) var(--ease-out);
  }

  @media (hover: hover) {
    .starter-chip:hover {
      background: var(--surface-hi, var(--fill-1));
      color: var(--text);
      border-color: var(--border-strong, var(--content-border));
    }
  }

  .starter-chip:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .starter-chip--accent {
    background: var(--accent-soft);
    border-color: color-mix(in srgb, var(--accent) 40%, transparent);
    color: var(--text);
    font-weight: 600;
  }

  .setup-pill {
    align-self: center;
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding-block: 5px;
    padding-inline: 12px 6px;
    margin-block-start: var(--space-2);
    border-radius: var(--radius-full);
    background: var(--surface);
    border: var(--hairline, 1px) solid var(--content-border);
    font-size: var(--text-xs);
  }

  .setup-pill-link {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--text-muted);
    text-decoration: none;
  }

  .setup-pill-link:hover {
    color: var(--text);
  }

  .setup-pill-link:focus-visible {
    outline: var(--focus-ring);
    outline-offset: 2px;
    border-radius: var(--radius-sm);
  }

  .setup-pill-progress {
    font-family: var(--font-mono);
    font-weight: 600;
    color: var(--accent-text, var(--accent));
    font-variant-numeric: tabular-nums;
  }

  .course-handoff {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .course-handoff-head {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .course-handoff-copy {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .course-handoff-badges {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .course-platform-name {
    font-family: var(--font-display);
    font-size: var(--text-md);
    font-weight: var(--display-weight, 600);
    color: var(--text);
  }

  .course-pill {
    font-size: var(--text-caption);
    font-weight: 600;
    padding: 2px 8px;
    border-radius: var(--radius-full);
    background: color-mix(in srgb, var(--course-brand) 16%, var(--surface));
    color: var(--text);
    border: var(--hairline, 1px) solid color-mix(in srgb, var(--course-brand) 34%, transparent);
  }

  .course-handoff-status {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }

  .course-handoff-actions {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .course-secondary-link {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    text-decoration: none;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
    border: 0;
  }

  .first-run {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    text-align: center;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }

  .first-run p { margin: 0; }

  .first-terms {
    font-size: 12px;
    color: var(--text-dim);
  }

  .mcp-hint {
    text-align: center;
    font-size: var(--text-sm);
    color: var(--text-muted);
    margin: 0;
  }

  .mcp-hint .inline-link {
    color: var(--accent-text);
    font-weight: 600;
  }

  .inline-link {
    display: inline-block;
    padding: 3px 0;
    line-height: 1.2;
    border: none;
    background: none;
    font: inherit;
    color: inherit;
    text-decoration: underline;
    text-decoration-color: color-mix(in srgb, currentColor 40%, transparent);
    text-underline-offset: 3px;
    cursor: pointer;
  }

  .inline-link:hover { color: var(--text); text-decoration-color: currentColor; }

  .stats-line {
    align-self: center;
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
    color: var(--text-dim);
    text-decoration: none;
    padding: 2px 8px;
    border-radius: 999px;
  }

  .stats-line:hover { color: var(--text-muted); background: var(--fill-1); }

  .state-line {
    margin: 0;
    text-align: center;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }

  .state-line--success {
    display: flex;
    justify-content: center;
    align-items: baseline;
    gap: 10px;
    animation: blur-fade 240ms var(--ease-out);
  }

  .state-line--success strong {
    color: var(--text);
    font-weight: 600;
  }

  .quiet-link {
    padding: 0;
    border: none;
    background: none;
    font: inherit;
    font-size: var(--text-sm);
    color: var(--accent-text, var(--accent));
    text-decoration: none;
    cursor: pointer;
  }

  .quiet-link:hover { text-decoration: underline; }

  .detected-chip {
    margin: 0 0 -4px;
    align-self: center;
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-muted);
  }

  .state-block,
  .error-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    text-align: center;
  }

  .state-title {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 650;
    color: var(--text);
  }

  .state-body {
    margin: 0;
    max-width: 52ch;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }

  .error-actions {
    display: flex;
    gap: 8px;
    margin-top: 8px;
  }

  .secondary-btn {
    height: 36px;
    padding: 0 14px;
    border: none;
    border-radius: var(--radius-md);
    background: var(--fill-1);
    color: var(--text);
    font: inherit;
    font-size: var(--text-sm);
    font-weight: 600;
    cursor: pointer;
  }

  .secondary-btn:hover { background: var(--fill-2); }

  .secondary-btn:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .download-primary-btn--auto {
    width: auto;
    height: 36px;
    font-size: var(--text-sm);
  }

  .error-details {
    width: 100%;
    margin-top: 4px;
    font-size: 12px;
    color: var(--text-dim);
  }

  .error-details summary {
    cursor: pointer;
    list-style: none;
  }

  .error-details summary::-webkit-details-marker { display: none; }

  .error-raw {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    margin-top: 8px;
    padding: 10px 12px;
    text-align: start;
    border-radius: var(--radius-md);
    background: var(--fill-1);
  }

  .error-raw code {
    flex: 1;
    font-family: var(--font-mono, ui-monospace, monospace);
    font-size: 11.5px;
    line-height: 1.5;
    color: var(--text-muted);
    word-break: break-word;
  }

  .batch-thumbnails {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: 13px;
    color: var(--text);
  }

  .batch-panel {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .pattern-preview {
    margin: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 11px;
    font-family: var(--font-mono, ui-monospace, monospace);
    color: var(--text-dim);
    overflow-wrap: anywhere;
  }

  .remote-clip-row {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .external-card {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 8px 8px 14px;
    border-radius: var(--radius-lg);
    background: var(--accent-soft);
    font-size: var(--text-sm);
  }

  .external-title { font-weight: 600; color: var(--text); white-space: nowrap; }

  .external-url {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-muted);
  }

  .dismiss-btn {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-dim);
    cursor: pointer;
  }

  .dismiss-btn:hover { color: var(--text); background: var(--fill-2); }

  .adv-head {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    margin-bottom: 8px;
  }

  .back-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 8px 4px 4px;
    border: none;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--text-muted);
    font: inherit;
    font-size: var(--text-sm);
    cursor: pointer;
  }

  :global([dir="rtl"]) .back-link svg { transform: scaleX(-1); }
  .back-link:hover { color: var(--text); background: var(--fill-1); }

  .adv-title {
    margin: 0;
    font-family: var(--font-display);
    font-size: 22px;
    font-weight: 700;
    letter-spacing: -0.02em;
  }

  @keyframes blur-fade {
    from { opacity: 0; transform: translateY(6px); filter: blur(4px); }
    to { opacity: 1; transform: none; filter: none; }
  }

  @media (prefers-reduced-motion: reduce) {
    .home-column,
    .state-line--success {
      animation: none;
    }

    .feedback-spinner {
      animation-duration: 1.5s;
    }
  }
</style>
