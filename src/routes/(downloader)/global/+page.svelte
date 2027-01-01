<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { ask, open as openDialog } from "@tauri-apps/plugin-dialog";
  import { readText } from "@tauri-apps/plugin-clipboard-manager";
  import { page } from "$app/state";
  import { get } from "svelte/store";
  import { t } from "$lib/i18n";
  import { classifyError, type ErrorKind } from "$lib/home/friendly-error";
  import { translateBackendError } from "$lib/error-translate";
  import { showToast, type ToastAction } from "$lib/stores/toast-store.svelte";
  import CanvasHeader from "#components/shell/CanvasHeader.svelte";
  import LoopMascot from "#components/mascot/LoopMascot.svelte";
  import ConnectorMarket from "#components/global/ConnectorMarket.svelte";
  import ConnectorHint from "#components/home/ConnectorHint.svelte";
  import SpotlightCard from "#components/global/SpotlightCard.svelte";
  import CourseCard from "#components/global/CourseCard.svelte";
  import CourseCurriculum from "#components/global/CourseCurriculum.svelte";
  import PlatformLogo from "#components/global/PlatformLogo.svelte";
  import {
    authProblem,
    isCloudflareError,
    type MarketEntry,
    type ResolveFallbackReason,
    type SessionStatus,
    type UrlLookup,
  } from "$lib/global/connector-market";
  import { keepJobOrigins, keptJobOrigins } from "$lib/global/job-origins";
  import { addToSelection } from "$lib/global/selection";
  import {
    collectDownloadable,
    detectPlatformIdFromUrl,
    isCourseLibrary,
    isLazyCourseCard,
    libraryEntries,
    platformLibraryUrl,
    platformName,
    platformVisual,
    protectedAlongside,
    protectedLeaves,
    sessionPlatformId,
    type GdTreeNode,
  } from "$lib/global/platform-visuals";

  type Tab = { id: string; url: string; title: string };
  type Sniffed = {
    id: number; tab_id: string; page_title: string; url: string;
    kind: string; mime: string; size: number | null;
  };
  type Resolved = {
    connector: string | null;
    tree: GdTreeNode;
    logs: string[];
    items: number;
    drm: number;
    ms: number;
    fallback_reason?: ResolveFallbackReason | null;
    suggested_connector?: string | null;
    images_only?: boolean;
  };
  type JobItem = { id: string; title: string; status: string; bytes: number; error?: string };
  type Job = {
    id: number; title: string; out_dir: string; status: string; total: number;
    done: number; skipped: number; drm: number; failed: number; handed_off: number;
    bytes: number; items: JobItem[];
  };
  type Connector = { manifest: { id: string; name: string; version: string; domains: string[] }; dir: string; dev: boolean };
  type LoginProfile = { dir: string; name: string; email: string | null };
  type LoginSource = { id: string; name: string; profiles: LoginProfile[]; running: boolean };
  type Imported = { from: string; profile: string } | null;
  type JobOrigin = import("$lib/global/job-origins").JobOrigin;
  type LibrarySnapshot = { resolved: Resolved; url: string };

  const KINDS = new Set(["folder", "video", "audio", "file", "subtitle", "text", "link", "hls", "dash", "document", "image", "quiz"]);
  const STATUSES = new Set(["queued", "running", "active", "done", "partial", "cancelled", "failed", "skipped", "drm", "handed_off"]);
  const FEATURED_PLATFORMS = ["udemy", "hotmart", "courseflix"] as const;

  let browserOpen = $state(false);
  let browserMode = $state("embedded");
  let browserState = $state("");
  let installed = $state<{ name: string; path: string }[]>([]);
  let tabs = $state<Tab[]>([]);
  let sniffed = $state<Sniffed[]>([]);
  let jobs = $state<Job[]>([]);
  let connectors = $state<Connector[]>([]);
  let outDir = $state("");
  let urlInput = $state("");
  let urlField = $state<HTMLInputElement | null>(null);
  let advancedUrl = $state("");
  let busy = $state("");
  let setupPlatformName = $state("");
  let errorRaw = $state("");
  let retryLast = $state<(() => Promise<void>) | null>(null);

  let resolved = $state<Resolved | null>(null);
  let resolvedUrl = $state("");
  let libraryReturn = $state<LibrarySnapshot | null>(null);
  let activeCourseId = $state<string | null>(null);
  let courseFilter = $state("");
  let selected = $state<Set<string>>(new Set());
  let collapsed = $state<Set<string>>(new Set());
  let maxHeight = $state<number | null>(null);
  let captionFormat = $state<"vtt" | "srt" | null>(null);
  let connectorOptValues = $state<Record<string, unknown>>({});
  let showLogs = $state(false);
  let showRawImages = $state(false);
  let sniffTab = $state<string | null>(null);
  let loginOpen = $state(false);
  let cloudflareOpen = $state(false);
  let importOpen = $state(false);
  let importSources = $state<LoginSource[]>([]);
  let importSource = $state("");
  let importProfile = $state("");
  let imported = $state<Imported>(null);
  let importResult = $state<Imported>(null);
  let loginNote = $state("");
  let syncingSession = $state(false);
  let jobOrigins = $state.raw<Record<number, JobOrigin>>(keptJobOrigins());
  let jobSpeeds = $state<Record<number, number>>({});
  let handledParam = "";
  let findSerial = 0;
  let sessionSerial = 0;
  let selectedPlatform = $state<string | null>(null);
  let sessionStatus = $state<SessionStatus | null>(null);
  const notifiedJobs = new Map<number, string>();
  const jobBytesSample = new Map<number, { bytes: number; ts: number }>();

  let marketKey = $state(0);
  let focusHelper = $derived(page.url.searchParams.get("helper") ?? "");

  let activePlatformId = $derived(sessionPlatformId(urlInput, focusHelper, selectedPlatform));
  let detectedUrlPlatform = $derived(urlInput.trim() && activePlatformId ? activePlatformId : null);
  let activePlatformLabel = $derived(connectorName(activePlatformId));
  let heroAccent = $derived(detectedUrlPlatform ? platformVisual(detectedUrlPlatform).color : "var(--accent)");
  let visibleSniffed = $derived(sniffTab ? sniffed.filter((s) => s.tab_id === sniffTab) : sniffed);
  let windowVisible = $derived(browserOpen && browserMode === "window");
  let errorKind = $derived<ErrorKind>(errorRaw ? classifyError(errorRaw) : "generic");
  let errorText = $derived(errorRaw ? translateBackendError(errorRaw, (k) => $t(k) as string) : "");
  let downloadable = $derived(resolved ? leafIds(resolved.tree) : []);
  let isImagesOnlyFallback = $derived(
    !!resolved &&
    !resolved.connector &&
    (Boolean(resolved.images_only) || resolved.fallback_reason === "images_only"),
  );
  let hasBlockingFallback = $derived(
    !!resolved &&
    (resolved.fallback_reason === "helper_not_installed" ||
      resolved.fallback_reason === "url_not_matched_by_helper" ||
      resolved.fallback_reason === "cloudflare_blocked"),
  );
  let onlyWholePage = $derived(
    !!resolved &&
    !hasBlockingFallback &&
    !isImagesOnlyFallback &&
    downloadable.length > 0 &&
    allLeaves(resolved.tree).every((n) => n.source?.format === "ytdlp"),
  );
  let libraryMode = $derived(
    !!resolved && !hasBlockingFallback && !isImagesOnlyFallback && isCourseLibrary(resolved.tree),
  );
  let libraryCourses = $derived.by(() => {
    if (!resolved || !libraryMode) return [];
    const list = libraryEntries(resolved.tree);
    const q = courseFilter.trim().toLowerCase();
    return q ? list.filter((c) => c.title.toLowerCase().includes(q)) : list;
  });
  let libraryHasLazy = $derived(libraryCourses.some(isLazyCourseCard));
  let focusedCourse = $derived.by<GdTreeNode | null>(() => {
    if (!resolved || hasBlockingFallback) return null;
    if (isImagesOnlyFallback && !showRawImages) return null;
    if (!libraryMode) return resolved.tree;
    if (!activeCourseId) return null;
    return libraryEntries(resolved.tree).find((c) => c.id === activeCourseId) ?? null;
  });
  let currentSource = $derived(importSources.find((s) => s.id === importSource));
  let sessionSourceLabel = $derived.by(() => {
    if (!sessionStatus) return "";
    if (sessionStatus.hint) return sessionStatus.hint;
    if (sessionStatus.source === "extension") return $t("global_dl.session_source_extension") as string;
    if (sessionStatus.source === "cookies") return $t("global_dl.session_source_cookies") as string;
    if (sessionStatus.source === "browser") return $t("global_dl.session_source_browser") as string;
    return "";
  });

  async function refresh() {
    const st: any = await invoke("gd_status");
    browserOpen = !!st.browser.open;
    browserMode = st.browser.mode ?? "embedded";
    installed = st.browser.installed ?? [];
    tabs = st.browser.tabs ?? [];
    connectors = st.connectors ?? [];
    jobs = st.jobs ?? [];
    if (!outDir) outDir = st.out_dir ?? "";
    sniffed = await invoke("gd_sniffed", { tabId: null });
  }

  async function refreshSessionStatus() {
    const connectorId = activePlatformId;
    const id = ++sessionSerial;
    if (!connectorId) {
      sessionStatus = null;
      return;
    }
    try {
      const status = await invoke<SessionStatus>("gd_session_status", { connectorId });
      if (id === sessionSerial && connectorId === activePlatformId) sessionStatus = status;
    } catch {
      if (id === sessionSerial) sessionStatus = null;
    }
  }

  $effect(() => {
    sessionStatus = null;
    void refreshSessionStatus();
  });

  async function run<T>(label: string, fn: () => Promise<T>, retry?: () => Promise<void>): Promise<T | undefined> {
    busy = label;
    errorRaw = "";
    retryLast = null;
    try {
      return await fn();
    } catch (e) {
      errorRaw = typeof e === "string" ? e : ((e as any)?.message ?? String(e));
      retryLast = retry ?? null;
    } finally {
      busy = "";
    }
  }

  function normalizeUrl(u: string) {
    const v = u.trim();
    if (!v) return "";
    return /^[a-z]+:\/\//i.test(v) || v.startsWith("about:") ? v : `https://${v}`;
  }

  async function loadConnectorCaptionOption(connectorId: string | null) {
    captionFormat = null;
    connectorOptValues = {};
    if (!connectorId) return;
    try {
      const res = await invoke<{ defs: { id: string; choices?: string[] }[]; values: Record<string, unknown> }>(
        "gd_connector_options",
        { id: connectorId },
      );
      const capDef = res.defs.find((d) => d.id === "caption_format");
      if (capDef) {
        connectorOptValues = { ...res.values };
        const raw = String(res.values.caption_format ?? "vtt").toLowerCase();
        captionFormat = raw === "srt" ? "srt" : "vtt";
      }
    } catch {}
  }

  async function updateCaptionFormat(format: "vtt" | "srt") {
    captionFormat = format;
    if (!resolved?.connector) return;
    const nextValues = { ...connectorOptValues, caption_format: format };
    connectorOptValues = nextValues;
    try {
      await invoke("gd_connector_options_set", { id: resolved.connector, values: nextValues });
    } catch (e) {
      showToast("error", typeof e === "string" ? e : String(e));
    }
  }

  function applyResolved(r: Resolved, url: string) {
    resolved = r;
    resolvedUrl = url;
    activeCourseId = null;
    courseFilter = "";
    showRawImages = false;
    cloudflareOpen = r.fallback_reason === "cloudflare_blocked";
    selected = new Set(leafIds(r.tree));
    const top = libraryEntries(r.tree);
    collapsed = new Set(top.length > 1 && leafIds(r.tree).length > 40 ? top.map((c) => c.id) : []);
    showLogs = false;
    void loadConnectorCaptionOption(r.connector);
  }

  function inspectCourse(course: GdTreeNode) {
    if (isLazyCourseCard(course) && course.origin && resolved) {
      libraryReturn = { resolved, url: resolvedUrl };
      urlInput = course.origin;
      void find(false, true);
      return;
    }
    activeCourseId = course.id;
    const ids = leafIds(course);
    selected = new Set(ids);
    const modules = (course.children ?? []).filter((c) => c.children?.length);
    collapsed = new Set(modules.length > 2 && ids.length > 30 ? modules.slice(1).map((c) => c.id) : []);
  }

  function backToLibrary() {
    if (libraryReturn) {
      const snap = libraryReturn;
      libraryReturn = null;
      urlInput = snap.url;
      applyResolved(snap.resolved, snap.url);
      return;
    }
    activeCourseId = null;
  }

  function collectAllFolderIds(node: GdTreeNode): string[] {
    const out: string[] = [];
    for (const c of node.children ?? []) {
      if (c.children?.length) {
        out.push(c.id, ...collectAllFolderIds(c));
      }
    }
    return out;
  }

  async function pasteFromClipboard() {
    try {
      const clip = (await readText())?.trim();
      if (!clip) {
        showToast("info", $t("toast.clipboard_empty") as string);
        return;
      }
      urlInput = clip;
      urlField?.focus();
    } catch {
      urlField?.focus();
    }
  }

  async function ensureHelperReadyForUrl(url: string): Promise<UrlLookup | null> {
    try {
      const lookup = await invoke<UrlLookup>("gd_connector_for_url", { url });
      if (!lookup.installed && lookup.catalog && lookup.catalog.compatible) {
        setupPlatformName = lookup.catalog.name;
        busy = "setup";
        await invoke("gd_market_install", { id: lookup.catalog.id });
        marketKey++;
        await refresh().catch(() => {});
        return await invoke<UrlLookup>("gd_connector_for_url", { url }).catch(() => lookup);
      }
      return lookup;
    } catch {
      return null;
    } finally {
      setupPlatformName = "";
    }
  }

  async function syncCookiesSilently(domains: string[]) {
    if (!domains.length) return;
    try {
      await invoke<number>("gd_sync_cookies", { domains });
    } catch {}
  }

  async function find(reload = false, keepLibraryReturn = false) {
    const url = normalizeUrl(urlInput);
    if (!url) {
      urlField?.focus();
      return;
    }
    const mine = ++findSerial;
    if (!keepLibraryReturn) libraryReturn = null;
    resolved = null;
    activeCourseId = null;
    cloudflareOpen = false;
    showRawImages = false;

    const r = await run(
      "find",
      async () => {
        const lookup = await ensureHelperReadyForUrl(url);
        if (mine !== findSerial) return undefined;
        const domains = lookup?.catalog?.domains ?? [];
        if (domains.length) await syncCookiesSilently(domains);
        if (mine !== findSerial) return undefined;
        busy = "find";
        return await invoke<Resolved>("gd_find", { url, reload, autoInstall: true });
      },
      () => find(reload, keepLibraryReturn),
    );
    if (mine !== findSerial) return;
    if (r) {
      applyResolved(r, url);
      if (r.fallback_reason === "cloudflare_blocked") {
        await showWindow(url);
      }
    }
    await refresh().catch(() => {});
    void refreshSessionStatus();
    if (!r && errorRaw) {
      if (isCloudflareError(errorRaw)) {
        cloudflareOpen = true;
        await showWindow(url);
      } else if (authProblem(errorRaw) && !loginOpen) {
        const target = await helperLoginUrl(url);
        if (target) await openLogin(target);
      }
    }
  }

  async function installSuggestedAndRetry(connectorId: string) {
    const name = connectorName(connectorId);
    setupPlatformName = name;
    await run("setup", async () => {
      await invoke("gd_market_install", { id: connectorId });
      marketKey++;
      await refresh().catch(() => {});
    });
    setupPlatformName = "";
    if (!errorRaw) await find(true);
  }

  async function openPlatformLibrary(id: string) {
    selectedPlatform = id;
    const target = platformLibraryUrl(id);
    if (target) {
      urlInput = target;
      await find();
      return;
    }
    urlField?.focus();
  }

  async function signInPlatform(id: string) {
    const url = urlInput;
    selectedPlatform = id;
    const target = platformLibraryUrl(id) ?? (detectedUrlPlatform === id ? normalizeUrl(url) : null);
    const login = (target ? await helperLoginUrl(target) : null) ?? (id === "udemy" ? "https://www.udemy.com/join/passwordless-auth/" : target);
    if (id !== activePlatformId || url !== urlInput) return;
    if (login) {
      await openLogin(login);
    } else {
      await showWindow(null);
    }
  }

  async function useBrowserSession() {
    if (syncingSession) return;
    syncingSession = true;
    const id = activePlatformId;
    const url = urlInput;
    const domains = sessionStatus?.domain
      ? [sessionStatus.domain]
      : id === "udemy"
        ? ["udemy.com"]
        : id === "hotmart"
          ? ["hotmart.com"]
          : [];
    try {
      const count = domains.length ? await invoke<number>("gd_sync_cookies", { domains }).catch(() => 0) : 0;
      if (id !== activePlatformId || url !== urlInput) return;
      await refreshSessionStatus();
      if (id !== activePlatformId || url !== urlInput) return;
      if (count > 0 && sessionStatus?.signed_in) {
        showToast("success", $t("global_dl.session_synced", { name: activePlatformLabel }) as string);
        if (urlInput.trim()) await find(true);
        else await openPlatformLibrary(id);
        return;
      }
      await toggleImport();
    } finally {
      syncingSession = false;
    }
  }

  async function helperLoginUrl(url: string): Promise<string | null> {
    try {
      const hit = await invoke<UrlLookup>("gd_connector_for_url", { url });
      return hit.installed?.login_url ?? hit.catalog?.login?.url ?? null;
    } catch {
      return null;
    }
  }

  async function openLogin(target: string) {
    importOpen = false;
    loginNote = "";
    await showWindow(target);
    if (!errorRaw) loginOpen = true;
  }

  async function startBrowser() {
    await run("browser", async () => {
      await invoke("gd_browser_start", { url: normalizeUrl(advancedUrl) || null });
      advancedUrl = "";
      await refresh();
    });
  }

  async function askWhileJobsRun(act: (force: boolean) => Promise<unknown>) {
    try {
      await act(false);
      return true;
    } catch (e) {
      if (!String(e).startsWith("BROWSER_BUSY")) throw e;
    }
    const yes = await ask($t("global_dl.browser_busy_body") as string, {
      title: $t("global_dl.browser_busy_title") as string,
      kind: "warning",
      okLabel: $t("global_dl.browser_busy_confirm") as string,
      cancelLabel: $t("global_dl.browser_busy_keep") as string,
    });
    if (yes) await act(true);
    return yes;
  }

  async function stopBrowser() {
    await run("browser", async () => {
      if (!(await askWhileJobsRun((force) => invoke("gd_browser_stop", { force })))) return;
      loginOpen = false;
      cloudflareOpen = false;
      await refresh();
    });
  }

  async function showWindow(url: string | null) {
    await run("window", async () => {
      await askWhileJobsRun((force) => invoke("gd_browser_show", { url, force }));
      await refresh();
    }, () => showWindow(url));
  }

  async function hideWindow() {
    await run("window", async () => {
      if (!(await askWhileJobsRun((force) => invoke("gd_browser_hide", { force })))) return;
      loginOpen = false;
      cloudflareOpen = false;
      await refresh();
    });
  }

  async function loginSite() {
    const url = normalizeUrl(urlInput);
    if (!url) {
      await signInPlatform(activePlatformId);
      return;
    }
    const target = (await helperLoginUrl(url)) ?? url;
    if (url === normalizeUrl(urlInput)) await openLogin(target);
  }

  async function openFromMarket(entry: MarketEntry) {
    selectedPlatform = entry.id;
    const lib = platformLibraryUrl(entry.id);
    if (lib) {
      urlInput = lib;
      await find();
      return;
    }
    const login = entry.login?.url;
    if (login && (await listsFrom(entry.id, login))) {
      urlInput = login;
      await find();
    } else if (login) {
      await openLogin(login);
    } else {
      urlField?.focus();
    }
  }

  async function listsFrom(id: string, url: string): Promise<boolean> {
    try {
      const hit = await invoke<UrlLookup>("gd_connector_for_url", { url });
      return hit.installed?.id === id;
    } catch {
      return false;
    }
  }

  async function matchingTabUrl(): Promise<string | null> {
    await refresh();
    for (const tab of [...tabs].reverse()) {
      if (!/^https?:/i.test(tab.url)) continue;
      try {
        const hit = await invoke<UrlLookup>("gd_connector_for_url", { url: tab.url });
        if (hit.installed) return tab.url;
      } catch {}
    }
    return null;
  }

  async function loggedIn() {
    if (!urlInput.trim()) {
      const matched = await matchingTabUrl();
      if (matched) {
        urlInput = matched;
      } else {
        const lib = platformLibraryUrl(activePlatformId);
        if (lib) {
          urlInput = lib;
        } else {
          loginNote = $t("global_dl.market.login_paste") as string;
          return;
        }
      }
    }
    loginOpen = false;
    cloudflareOpen = false;
    loginNote = "";
    await find(true);
  }

  async function toggleImport() {
    if (importOpen) {
      importOpen = false;
      return;
    }
    loginOpen = false;
    importResult = null;
    const r = await run("import", () => invoke<{ sources: LoginSource[]; imported: Imported }>("gd_browser_sources"));
    if (!r) return;
    importSources = r.sources;
    imported = r.imported && (r.imported as any).from ? r.imported : null;
    importSource = importSources[0]?.id ?? "";
    importProfile = importSources[0]?.profiles[0]?.dir ?? "";
    importOpen = true;
  }

  function pickSource(id: string) {
    importSource = id;
    importProfile = importSources.find((s) => s.id === id)?.profiles[0]?.dir ?? "";
  }

  async function runImport() {
    if (!importSource) return;
    const r = await run(
      "import",
      () => invoke<{ from: string; profile: string }>("gd_browser_import", { source: importSource, profile: importProfile || null }),
      runImport,
    );
    if (!r) return;
    importResult = r;
    imported = r;
    showToast("success", $t("global_dl.import_done", { from: r.from, profile: r.profile }) as string);
    await refresh().catch(() => {});
    void refreshSessionStatus();
  }

  async function openAdvancedUrl() {
    const url = normalizeUrl(advancedUrl);
    if (!url) return;
    if (!browserOpen) return startBrowser();
    await run("tab", async () => {
      await invoke("gd_tab", { action: "open", tabId: null, url });
      advancedUrl = "";
    });
  }

  async function tabAction(action: string, tab: Tab) {
    await run("tab", () => invoke("gd_tab", { action, tabId: tab.id, url: null }));
  }

  async function resolveTab(tab: Tab) {
    urlInput = tab.url;
    resolved = null;
    const r = await run("find", () => invoke<Resolved>("gd_resolve", { url: tab.url, tabId: tab.id }), () => resolveTab(tab));
    if (r) applyResolved(r, tab.url);
  }

  function allLeaves(n: GdTreeNode): GdTreeNode[] {
    return collectDownloadable(n);
  }

  function leafIds(n: GdTreeNode): string[] {
    return allLeaves(n).map((x) => x.id);
  }

  function checkState(n: GdTreeNode): "all" | "some" | "none" {
    const ids = leafIds(n);
    if (!ids.length) return "none";
    const c = ids.filter((i) => selected.has(i)).length;
    return c === 0 ? "none" : c === ids.length ? "all" : "some";
  }

  function toggle(n: GdTreeNode) {
    const ids = leafIds(n);
    const next = new Set(selected);
    const on = checkState(n) !== "all";
    for (const i of ids) (on ? next.add(i) : next.delete(i));
    selected = next;
  }

  function toggleCollapse(n: GdTreeNode) {
    const next = new Set(collapsed);
    next.has(n.id) ? next.delete(n.id) : next.add(n.id);
    collapsed = next;
  }

  async function pickOutDir() {
    const dir = await openDialog({ directory: true, defaultPath: outDir || undefined });
    if (typeof dir === "string") outDir = dir;
  }

  async function startJob(tree: GdTreeNode, ids: string[] | null, dir: string, height: number | null) {
    await run("download", async () => {
      const job = await invoke<Job>("gd_download", { tree, selected: ids, outDir: dir, maxHeight: height });
      jobOrigins = { ...jobOrigins, [job.id]: { tree, outDir: dir, maxHeight: height } };
      keepJobOrigins(jobOrigins);
      await refresh();
    }, () => startJob(tree, ids, dir, height));
  }

  async function downloadCourse(course: GdTreeNode) {
    if (!resolved) return;
    const ids = leafIds(course);
    await startJob(resolved.tree, [...ids, ...protectedAlongside(course, new Set(ids))], outDir, maxHeight);
  }

  async function downloadFocused() {
    if (!resolved || !focusedCourse) return;
    const scopeIds = leafIds(focusedCourse).filter((id) => selected.has(id));
    if (!scopeIds.length) return;
    await startJob(resolved.tree, [...scopeIds, ...protectedAlongside(focusedCourse, selected)], outDir, maxHeight);
  }

  async function retryItems(j: Job, ids: string[]) {
    const o = jobOrigins[j.id];
    if (!o || !ids.length) return;
    await startJob(o.tree, ids, o.outDir, o.maxHeight);
  }

  async function downloadSniffed(s: Sniffed) {
    await run("download", async () => {
      await invoke("gd_download_sniffed", { id: s.id, outDir });
      await refresh();
    });
  }

  async function openFolder(path: string) {
    await run("folder", async () => {
      try {
        await invoke("open_path_default", { path });
      } catch {
        await invoke("reveal_file", { path });
      }
    });
  }

  async function addConnector() {
    const dir = await openDialog({ directory: true });
    if (typeof dir !== "string") return;
    await run("connector", async () => {
      await invoke("gd_connector_install_dev", { dir });
      await refresh();
      marketKey++;
    });
  }

  async function removeDevConnector(c: Connector) {
    await run("connector", async () => {
      await invoke("gd_connector_remove", { id: c.manifest.id });
      await refresh();
      marketKey++;
    });
  }

  function connectorName(id: string) {
    return connectors.find((c) => c.manifest.id === id)?.manifest.name ?? platformName(id);
  }

  function kindLabel(k: string) {
    return $t(`global_dl.kind.${KINDS.has(k) ? k : "file"}`);
  }

  function statusLabel(s: string) {
    return STATUSES.has(s) ? $t(`global_dl.status.${s}`) : s;
  }

  function itemError(raw: string | undefined) {
    return raw ? translateBackendError(raw, (k) => $t(k) as string, (k, vars) => $t(k, vars) as string) : "";
  }

  function sampleJobSpeed(job: Job) {
    const now = Date.now();
    if (job.status !== "running") {
      jobBytesSample.delete(job.id);
      if (jobSpeeds[job.id]) {
        const { [job.id]: _gone, ...rest } = jobSpeeds;
        jobSpeeds = rest;
      }
      return;
    }
    const prev = jobBytesSample.get(job.id);
    if (prev && now - prev.ts >= 400 && job.bytes >= prev.bytes) {
      const rate = Math.round(((job.bytes - prev.bytes) * 1000) / (now - prev.ts));
      if (rate > 0) jobSpeeds = { ...jobSpeeds, [job.id]: rate };
      jobBytesSample.set(job.id, { bytes: job.bytes, ts: now });
    } else if (!prev) {
      jobBytesSample.set(job.id, { bytes: job.bytes, ts: now });
    }
  }

  function notifyJobTerminal(job: Job) {
    if (job.status !== "done" && job.status !== "partial" && job.status !== "failed") return;
    if (notifiedJobs.get(job.id) === job.status) return;
    notifiedJobs.set(job.id, job.status);
    const tr = get(t);
    const actions: ToastAction[] = [];
    if (job.done + job.skipped > 0 && job.out_dir) {
      actions.push({
        label: tr("global_dl.open_folder") as string,
        primary: job.status === "done",
        onClick: () => openFolder(job.out_dir),
      });
    }
    const failedIds = job.items.filter((i) => i.status === "failed").map((i) => i.id);
    if (failedIds.length > 0 && jobOrigins[job.id]) {
      actions.push({
        label: tr("global_dl.retry_failed") as string,
        primary: job.status !== "done",
        onClick: () => retryItems(job, failedIds),
      });
    }
    if (job.status === "done") {
      showToast("success", job.title, { title: tr("global_dl.job_done_title") as string, actions });
    } else if (job.status === "partial") {
      showToast("warning", job.title, { title: tr("global_dl.job_partial_title") as string, actions });
    } else {
      showToast("error", job.title, { title: tr("global_dl.job_failed_title") as string, actions });
    }
  }

  function bytes(n: number | null | undefined) {
    if (!n) return "";
    const u = ["B", "KB", "MB", "GB", "TB"];
    let i = 0;
    let v = n;
    while (v >= 1024 && i < u.length - 1) {
      v /= 1024;
      i++;
    }
    return `${v.toFixed(v >= 10 || i === 0 ? 0 : 1)} ${u[i]}`;
  }

  function host(u: string) {
    try {
      return new URL(u).host;
    } catch {
      return u;
    }
  }

  function shortUrl(u: string) {
    try {
      const x = new URL(u);
      const last = x.pathname.split("/").filter(Boolean).pop() ?? "";
      return `${x.host}/…/${last}`;
    } catch {
      return u;
    }
  }

  $effect(() => {
    const param = page.url.searchParams.get("url");
    if (!param || param === handledParam) return;
    handledParam = param;
    untrack(() => {
      urlInput = param;
      const detected = detectPlatformIdFromUrl(param);
      if (detected) selectedPlatform = detected;
      marketKey++;
      void find();
    });
  });

  onMount(() => {
    void refresh().catch(() => {});
    const un = listen<any>("global-dl:event", (e) => {
      const ev = e.payload;
      if (ev.kind === "browser") {
        browserState = ev.state;
        if (ev.state === "open" || ev.state === "closed") void refresh().catch(() => {});
      } else if (ev.kind === "tabs") {
        tabs = ev.tabs;
        browserOpen = true;
      } else if (ev.kind === "sniffed") {
        sniffed = [...sniffed, ev.item].slice(-600);
        if (ev.item.kind === "hls" || ev.item.kind === "dash") {
          invoke<Sniffed[]>("gd_sniffed", { tabId: null }).then((list) => (sniffed = list)).catch(() => {});
        }
      } else if (ev.kind === "sniffed_removed") {
        const gone = new Set<number>(ev.ids);
        sniffed = sniffed.filter((s) => !gone.has(s.id));
      } else if (ev.kind === "job") {
        const i = jobs.findIndex((j) => j.id === ev.job.id);
        jobs = i < 0 ? [...jobs, ev.job] : jobs.map((j) => (j.id === ev.job.id ? ev.job : j));
        sampleJobSpeed(ev.job);
        notifyJobTerminal(ev.job);
      }
    });
    return () => {
      un.then((f) => f());
    };
  });
</script>

{#snippet emptyTips()}
  <ul class="tips">
    <li>
      <span>{$t("global_dl.empty_login")}</span>
      <button type="button" class="btn btn-secondary btn-sm" onclick={loginSite} disabled={!!busy}>{$t("global_dl.login_site")}</button>
    </li>
    <li>
      <span>{$t("global_dl.empty_play")}</span>
      <button type="button" class="btn btn-secondary btn-sm" onclick={() => showWindow(resolvedUrl || normalizeUrl(urlInput))} disabled={!!busy}>{$t("global_dl.show_window")}</button>
    </li>
    <li>
      <span>{$t("global_dl.empty_again")}</span>
      <button type="button" class="btn btn-secondary btn-sm" onclick={() => find(true)} disabled={!!busy}>{$t("global_dl.find_again")}</button>
    </li>
  </ul>
{/snippet}

<section class="gd">
  <CanvasHeader title={$t("global_dl.title") as string} subtitle={$t("global_dl.subtitle") as string}>
    {#snippet actions()}
      {#if browserState === "downloading" && !browserOpen}
        <span class="pill" role="status">{$t("global_dl.browser_downloading")}</span>
      {:else if windowVisible}
        <span class="pill pill-on">
          <span class="live-dot" aria-hidden="true"></span>
          {$t("global_dl.browser_window_on")}
        </span>
        <button type="button" class="btn btn-secondary btn-sm" onclick={hideWindow} disabled={busy === "window"}>{$t("global_dl.hide_window")}</button>
      {/if}
    {/snippet}
  </CanvasHeader>

  <SpotlightCard accent={heroAccent} class="hero-card">
    <form class="hero" onsubmit={(e) => { e.preventDefault(); find(); }}>
      <div class="hero-row">
        <div class="input-wrap" class:has-logo={!!detectedUrlPlatform}>
          {#if detectedUrlPlatform}
            <span class="input-logo">
              <PlatformLogo id={detectedUrlPlatform} name="" size={24} rounded="sm" />
            </span>
          {:else}
            <svg class="input-ic" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M8.5 11.5a4 4 0 0 0 5.66 0l2-2a4 4 0 0 0-5.66-5.66l-1.1 1.1" />
              <path d="M11.5 8.5a4 4 0 0 0-5.66 0l-2 2a4 4 0 0 0 5.66 5.66l1.1-1.1" />
            </svg>
          {/if}
          <input
            id="gd-url"
            type="text"
            inputmode="url"
            aria-label={$t("global_dl.hero_label") as string}
            bind:this={urlField}
            bind:value={urlInput}
            placeholder={$t("global_dl.url_placeholder") as string}
            spellcheck="false"
            autocomplete="off"
          />
          {#if urlInput.trim()}
            <button
              type="button"
              class="input-clear"
              onclick={() => { urlInput = ""; urlField?.focus(); }}
              aria-label={$t("global_dl.clear_url") as string}
              title={$t("global_dl.clear_url") as string}
            >
              <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
                <path d="M4 4l8 8M12 4l-8 8" />
              </svg>
            </button>
          {/if}
        </div>
        <button class="btn btn-primary btn-lg hero-btn" type="submit" disabled={!urlInput.trim() || busy === "find" || busy === "setup"}>
          {#if busy === "find" || busy === "setup"}<span class="spinner" aria-hidden="true"></span>{/if}
          {$t("global_dl.find")}
        </button>
      </div>

      <div class="hero-actions">
        <button class="chip-btn" type="button" onclick={pasteFromClipboard}>
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <rect x="5" y="2.5" width="6" height="2.5" rx="1" />
            <path d="M5 4H3.8A1.3 1.3 0 0 0 2.5 5.3v7.9a1.3 1.3 0 0 0 1.3 1.3h8.4a1.3 1.3 0 0 0 1.3-1.3V5.3A1.3 1.3 0 0 0 12.2 4H11" />
          </svg>
          {$t("global_dl.paste_link")}
        </button>
        <button class="chip-btn" type="button" onclick={loginSite} disabled={busy === "window"}>
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="8" cy="5.5" r="2.5" />
            <path d="M3.5 13.5c.8-2.3 2.5-3.5 4.5-3.5s3.7 1.2 4.5 3.5" />
          </svg>
          {$t("global_dl.login_site")}
        </button>
        <button class="chip-btn" class:chip-btn--ok={!!imported || sessionStatus?.signed_in} type="button" onclick={useBrowserSession} aria-expanded={importOpen} disabled={syncingSession || (busy === "import" && !importOpen)}>
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M8 2.5v7M5 6.5L8 9.5l3-3M3 12.5h10" />
          </svg>
          {$t("global_dl.session_use_browser")}
        </button>
      </div>

      {#if sessionStatus}
        {#if sessionStatus.signed_in}
          <div class="session-bar session-bar--ok" role="status">
            <div class="session-copy">
              <span class="live-dot" aria-hidden="true"></span>
              <span>
                {sessionSourceLabel
                  ? $t("global_dl.session_signed_in_via", { name: activePlatformLabel, source: sessionSourceLabel })
                  : $t("global_dl.session_signed_in", { name: activePlatformLabel })}
              </span>
            </div>
            <div class="session-actions">
              {#if urlInput.trim()}
                <button type="button" class="btn btn-primary btn-sm" onclick={() => find()} disabled={busy === "find" || busy === "setup"}>
                  {$t("global_dl.load_course")}
                </button>
              {/if}
              {#if platformLibraryUrl(activePlatformId)}
                <button type="button" class="btn btn-secondary btn-sm" onclick={() => openPlatformLibrary(activePlatformId)} disabled={busy === "find" || busy === "setup"}>
                  {$t("global_dl.browse_my_courses")}
                </button>
              {/if}
            </div>
          </div>
        {:else if detectedUrlPlatform || selectedPlatform}
          <div class="session-bar" role="status">
            <div class="session-copy">
              <PlatformLogo id={activePlatformId} name={activePlatformLabel} size={22} rounded="sm" />
              <span>{$t("global_dl.session_not_signed_in", { name: activePlatformLabel })}</span>
            </div>
            <div class="session-actions">
              <button type="button" class="btn btn-primary btn-sm" onclick={() => signInPlatform(activePlatformId)} disabled={busy === "window"}>
                {$t("global_dl.sign_in_platform", { name: activePlatformLabel })}
              </button>
              <button type="button" class="btn btn-secondary btn-sm" onclick={useBrowserSession} disabled={syncingSession}>
                {$t("global_dl.session_use_browser")}
              </button>
            </div>
          </div>
        {/if}
      {/if}

      {#if !browserOpen && installed.length === 0}
        <p class="hint">{$t("global_dl.no_browser_hint")}</p>
      {/if}
    </form>
  </SpotlightCard>

  {#if !resolved && busy !== "find" && busy !== "setup"}
    <ConnectorHint url={urlInput} offerOnly />
  {/if}

  {#if cloudflareOpen && resolved?.fallback_reason !== "cloudflare_blocked"}
    <section class="card callout" role="alert">
      <h2>{$t("global_dl.cloudflare_title")}</h2>
      <p>{$t("global_dl.cloudflare_body")}</p>
      <div class="row">
        <button type="button" class="btn btn-primary btn-sm" onclick={() => find(true)} disabled={busy === "find"}>
          {$t("global_dl.cloudflare_continue")}
        </button>
        <button type="button" class="btn btn-secondary btn-sm" onclick={() => showWindow(resolvedUrl || normalizeUrl(urlInput))} disabled={busy === "window"}>
          {$t("global_dl.show_window")}
        </button>
        <button type="button" class="btn btn-ghost btn-sm" onclick={() => (cloudflareOpen = false)}>{$t("global_dl.close")}</button>
      </div>
    </section>
  {:else if loginOpen}
    <section class="card callout" aria-live="polite">
      <h2>{$t("global_dl.login_title")}</h2>
      <p>{$t("global_dl.login_hint")}</p>
      {#if loginNote}<p role="status">{loginNote}</p>{/if}
      <div class="row">
        <button type="button" class="btn btn-primary" onclick={loggedIn} disabled={busy === "find"}>{$t("global_dl.login_done")}</button>
        <button type="button" class="btn btn-ghost" onclick={hideWindow} disabled={busy === "window"}>{$t("global_dl.hide_window")}</button>
      </div>
    </section>
  {/if}

  {#if importOpen}
    <section class="card callout">
      <h2>{$t("global_dl.import_title")}</h2>
      <p>{$t("global_dl.import_hint")}</p>
      {#if importSources.length === 0}
        <p class="empty">{$t("global_dl.import_none")}</p>
      {:else}
        <div class="row">
          <label class="field">
            <span>{$t("global_dl.import_browser")}</span>
            <select value={importSource} onchange={(e) => pickSource((e.currentTarget as HTMLSelectElement).value)}>
              {#each importSources as s (s.id)}
                <option value={s.id}>{s.name}</option>
              {/each}
            </select>
          </label>
          {#if (currentSource?.profiles.length ?? 0) > 1}
            <label class="field">
              <span>{$t("global_dl.import_profile")}</span>
              <select bind:value={importProfile}>
                {#each currentSource?.profiles ?? [] as p (p.dir)}
                  <option value={p.dir}>{p.email ? `${p.name} (${p.email})` : p.name}</option>
                {/each}
              </select>
            </label>
          {/if}
          <button type="button" class="btn btn-primary" onclick={runImport} disabled={busy === "import"}>
            {#if busy === "import"}<span class="spinner" aria-hidden="true"></span>{/if}
            {$t("global_dl.import_button")}
          </button>
          <button type="button" class="btn btn-ghost" onclick={() => (importOpen = false)}>{$t("global_dl.close")}</button>
        </div>
        {#if currentSource?.running}
          <p class="hint">{$t("global_dl.import_running", { name: currentSource.name })}</p>
        {/if}
      {/if}
      {#if importResult}
        <p class="ok" role="status">{$t("global_dl.import_done", { from: importResult.from, profile: importResult.profile })}</p>
        {#if urlInput.trim()}
          <button type="button" class="btn btn-secondary btn-sm" onclick={() => find(true)}>{$t("global_dl.find_again")}</button>
        {/if}
      {:else if imported}
        <p class="hint">{$t("global_dl.import_last", { from: imported.from, profile: imported.profile })}</p>
      {/if}
    </section>
  {/if}

  {#if errorRaw && !cloudflareOpen}
    <section class="card error" role="alert">
      <h2>{$t(`omnibox.err.${errorKind}.title`)}</h2>
      <p>{errorKind === "generic" ? $t("global_dl.error_body") : errorKind === "login" ? $t("global_dl.error_login") : $t(`omnibox.err.${errorKind}.body`)}</p>
      <div class="row">
        {#if retryLast}
          <button type="button" class="btn btn-primary btn-sm" onclick={() => retryLast?.()}>{$t("global_dl.retry")}</button>
        {/if}
        {#if errorKind === "login"}
          <button type="button" class="btn btn-secondary btn-sm" onclick={loginSite}>{$t("global_dl.login_site")}</button>
        {/if}
        <button type="button" class="btn btn-ghost btn-sm" onclick={() => (errorRaw = "")}>{$t("global_dl.close")}</button>
      </div>
      <details class="details">
        <summary>{$t("global_dl.error_details")}</summary>
        <code>{errorText !== errorRaw ? `${errorText}\n${errorRaw}` : errorRaw}</code>
      </details>
    </section>
  {/if}

  {#if busy === "setup" || busy === "find"}
    <section class="card loading-stage" role="status" aria-live="polite">
      <LoopMascot variant="analyzing" size={76} />
      <div class="loading-copy">
        <strong>
          {busy === "setup" && setupPlatformName
            ? $t("global_dl.setting_up_platform", { name: setupPlatformName })
            : $t("global_dl.finding")}
        </strong>
        <span class="note">{urlInput.trim()}</span>
      </div>
    </section>
  {:else if resolved}
    {#if resolved.fallback_reason === "helper_not_installed" && resolved.suggested_connector}
      {@const suggestedId = resolved.suggested_connector}
      {@const suggestedName = connectorName(suggestedId)}
      <section class="card recovery-card" role="status">
        <PlatformLogo id={suggestedId} name={suggestedName} size={44} rounded="lg" />
        <div class="recovery-copy">
          <h2>{$t("global_dl.recovery_install_title", { name: suggestedName })}</h2>
          <p>{$t("global_dl.recovery_install_body", { name: suggestedName })}</p>
        </div>
        <div class="row">
          <button type="button" class="btn btn-primary btn-sm" onclick={() => installSuggestedAndRetry(suggestedId)} disabled={!!busy}>
            {$t("global_dl.recovery_install_cta", { name: suggestedName })}
          </button>
        </div>
      </section>
    {:else if resolved.fallback_reason === "url_not_matched_by_helper"}
      {@const helperId = resolved.suggested_connector ?? detectedUrlPlatform ?? activePlatformId}
      {@const helperName = connectorName(helperId)}
      {@const libUrl = platformLibraryUrl(helperId)}
      <section class="card recovery-card" role="status">
        <PlatformLogo id={helperId} name={helperName} size={44} rounded="lg" />
        <div class="recovery-copy">
          <h2>{$t("global_dl.recovery_unmatched_title", { name: helperName })}</h2>
          <p>{$t("global_dl.recovery_unmatched_body", { name: helperName })}</p>
        </div>
        <div class="row">
          {#if libUrl}
            <button type="button" class="btn btn-primary btn-sm" onclick={() => openPlatformLibrary(helperId)} disabled={!!busy}>
              {$t("global_dl.recovery_open_my_courses", { name: helperName })}
            </button>
          {/if}
          <button type="button" class="btn btn-secondary btn-sm" onclick={() => showWindow(resolvedUrl || normalizeUrl(urlInput))} disabled={!!busy}>
            {$t("global_dl.show_window")}
          </button>
          <button type="button" class="btn btn-ghost btn-sm" onclick={() => (resolved = null)}>
            {$t("global_dl.close")}
          </button>
        </div>
      </section>
    {:else if resolved.fallback_reason === "cloudflare_blocked"}
      <section class="card recovery-card" role="alert">
        <LoopMascot variant="error" size={64} />
        <div class="recovery-copy">
          <h2>{$t("global_dl.cloudflare_title")}</h2>
          <p>{$t("global_dl.cloudflare_body")}</p>
        </div>
        <div class="row">
          <button type="button" class="btn btn-primary btn-sm" onclick={() => find(true)} disabled={!!busy}>
            {$t("global_dl.cloudflare_continue")}
          </button>
          <button type="button" class="btn btn-secondary btn-sm" onclick={() => showWindow(resolvedUrl || normalizeUrl(urlInput))} disabled={!!busy}>
            {$t("global_dl.show_window")}
          </button>
          <button
            type="button"
            class="btn btn-ghost btn-sm"
            onclick={() => {
              cloudflareOpen = false;
              resolved = null;
            }}
          >
            {$t("global_dl.close")}
          </button>
        </div>
      </section>
    {:else if isImagesOnlyFallback}
      <section class="card recovery-card" role="status">
        <LoopMascot variant="unsupported" size={68} />
        <div class="recovery-copy">
          <h2>{$t("global_dl.images_only_title")}</h2>
          <p>{$t("global_dl.images_only_body")}</p>
        </div>
        <div class="row">
          <button type="button" class="btn btn-primary btn-sm" onclick={loginSite} disabled={!!busy}>
            {$t("global_dl.images_only_signin")}
          </button>
          <button type="button" class="btn btn-secondary btn-sm" onclick={() => showWindow(resolvedUrl || normalizeUrl(urlInput))} disabled={!!busy}>
            {$t("global_dl.show_window")}
          </button>
          <button type="button" class="btn btn-ghost btn-sm" onclick={() => (showRawImages = !showRawImages)} aria-expanded={showRawImages}>
            {showRawImages
              ? $t("global_dl.images_only_hide")
              : $t("global_dl.images_only_show", { count: downloadable.length })}
          </button>
        </div>
      </section>
      {#if showRawImages && focusedCourse}
        <CourseCurriculum
          course={focusedCourse}
          connectorId={resolved.connector}
          connectorLabel=""
          {selected}
          {collapsed}
          {outDir}
          bind:maxHeight
          busy={busy === "download"}
          showBack={false}
          onToggleNode={toggle}
          onToggleCollapse={toggleCollapse}
          onSelectAll={() => (selected = new Set(leafIds(focusedCourse!)))}
          onSelectNone={() => (selected = new Set())}
          onSelectIds={(ids) => (selected = addToSelection(selected, ids))}
          onExpandAll={() => (collapsed = new Set())}
          onCollapseAll={() => (collapsed = new Set(collectAllFolderIds(focusedCourse!)))}
          onPickOutDir={pickOutDir}
          onDownload={downloadFocused}
        />
      {/if}
    {:else if libraryMode && !focusedCourse}
      <section class="library">
        <header class="library-head">
          <div class="library-id">
            {#if resolved.connector}
              <PlatformLogo id={resolved.connector} name={connectorName(resolved.connector)} size={40} rounded="lg" />
            {:else}
              <LoopMascot variant="success" size={48} />
            {/if}
            <div class="library-copy">
              <h2>{resolved.tree.title}</h2>
              <span class="note">
                {resolved.connector ? $t("global_dl.via_connector", { name: connectorName(resolved.connector) }) : $t("global_dl.via_page")}
                · {$t("global_dl.courses_count", { count: libraryEntries(resolved.tree).length })}
              </span>
            </div>
          </div>
          <div class="library-actions">
            {#if libraryEntries(resolved.tree).length > 4}
              <input
                class="course-search"
                type="search"
                bind:value={courseFilter}
                placeholder={$t("global_dl.search_courses") as string}
                aria-label={$t("global_dl.search_courses") as string}
                spellcheck="false"
              />
            {/if}
            {#if !libraryHasLazy && downloadable.length > 0}
              <button
                type="button"
                class="btn btn-primary btn-sm"
                onclick={() => startJob(resolved!.tree, downloadable, outDir, maxHeight)}
                disabled={busy === "download"}
              >
                {$t("global_dl.download_all", { count: downloadable.length })}
              </button>
            {/if}
          </div>
        </header>

        <div class="courses-grid">
          {#each libraryCourses as course (course.id)}
            <CourseCard
              {course}
              connectorId={resolved.connector}
              busy={busy === "download" || busy === "find"}
              onInspect={inspectCourse}
              onDownload={downloadCourse}
            />
          {/each}
        </div>
      </section>
    {:else if downloadable.length === 0 && resolved.drm > 0}
      <section class="card">
        <h2 class="sub">{resolved.tree.title}</h2>
        <p class="hint">{$t("global_dl.drm_all")}</p>
        <ul class="drm-names">
          {#each protectedLeaves(resolved.tree) as item (item.id)}
            <li>{item.title}</li>
          {/each}
        </ul>
      </section>
    {:else if downloadable.length === 0}
      <section class="card">
        <h2 class="sub">{$t("global_dl.empty_title")}</h2>
        <p class="hint">{$t("global_dl.empty_try")}</p>
        {@render emptyTips()}
      </section>
    {:else if focusedCourse}
      {#if onlyWholePage}
        <details class="card soft">
          <summary>{$t("global_dl.only_page")}</summary>
          {@render emptyTips()}
        </details>
      {/if}
      <div class="loaded-banner">
        <LoopMascot variant="success" size={56} />
        <span class="note">{$t("global_dl.course_ready_hint")}</span>
      </div>
      <CourseCurriculum
        course={focusedCourse}
        connectorId={resolved.connector}
        connectorLabel={resolved.connector ? connectorName(resolved.connector) : ""}
        {selected}
        {collapsed}
        {outDir}
        bind:maxHeight
        {captionFormat}
        busy={busy === "download"}
        showBack={libraryMode || !!libraryReturn}
        onBack={backToLibrary}
        onCaptionFormatChange={updateCaptionFormat}
        onToggleNode={toggle}
        onToggleCollapse={toggleCollapse}
        onSelectAll={() => (selected = new Set(leafIds(focusedCourse!)))}
        onSelectNone={() => (selected = new Set())}
        onSelectIds={(ids) => (selected = addToSelection(selected, ids))}
        onExpandAll={() => (collapsed = new Set())}
        onCollapseAll={() => (collapsed = new Set(collectAllFolderIds(focusedCourse!)))}
        onPickOutDir={pickOutDir}
        onDownload={downloadFocused}
      />
    {/if}

    {#if resolved.logs.length || resolved.ms}
      <div class="logs-wrap">
        <button type="button" class="btn btn-ghost btn-sm" onclick={() => (showLogs = !showLogs)} aria-expanded={showLogs}>
          {$t("global_dl.logs")}
        </button>
        {#if showLogs}
          <pre class="logs">{[`${resolved.ms} ms`, ...resolved.logs].join("\n")}</pre>
        {/if}
      </div>
    {/if}
  {:else if !jobs.length}
    <section class="empty-stage">
      <div class="empty-hero">
        <LoopMascot variant="idle" size={88} />
        <div class="empty-copy">
          <h2>{$t("global_dl.quick_start_title")}</h2>
          <p>{$t("global_dl.quick_start_desc")}</p>
          <div class="quick-platforms">
            {#each FEATURED_PLATFORMS as pid (pid)}
              <button
                type="button"
                class="quick-platform-btn"
                class:active={activePlatformId === pid}
                onclick={() => openPlatformLibrary(pid)}
                disabled={!!busy}
              >
                <PlatformLogo id={pid} name="" size={22} rounded="sm" />
                <span>{platformName(pid)}</span>
              </button>
            {/each}
          </div>
        </div>
      </div>

      <ol class="how-strip" aria-label={$t("global_dl.steps_title") as string}>
        <li class="how-card">
          <span class="how-step" aria-hidden="true">1</span>
          <strong>{$t("global_dl.step_pick_platform")}</strong>
        </li>
        <li class="how-card">
          <span class="how-step" aria-hidden="true">2</span>
          <strong>{$t("global_dl.step_sign_in_short")}</strong>
        </li>
        <li class="how-card">
          <span class="how-step" aria-hidden="true">3</span>
          <strong>{$t("global_dl.step_download_short")}</strong>
        </li>
      </ol>
    </section>
  {/if}

  {#if jobs.length}
    <section class="card">
      <header class="card-head">
        <h2>{$t("global_dl.jobs")}</h2>
        <button type="button" class="btn btn-ghost btn-sm" onclick={async () => { await invoke("gd_jobs_clear"); await refresh(); }}>
          {$t("global_dl.clear_finished")}
        </button>
      </header>
      <ul class="jobs">
        {#each [...jobs].reverse() as j (j.id)}
          {@const finished = j.done + j.skipped + j.drm + j.failed + j.handed_off}
          {@const pct = j.total ? Math.round((finished / j.total) * 100) : 0}
          {@const failedItems = j.items.filter((i) => i.status === "failed")}
          {@const protectedItems = j.items.filter((i) => i.status === "drm")}
          {@const speed = jobSpeeds[j.id] ?? 0}
          <li class="job">
            <div class="job-row">
              <span class="tab-title" title={j.title}>{j.title}</span>
              <span class="note tabular">
                {$t("global_dl.job_progress", { finished, total: j.total })}{j.bytes ? ` · ${bytes(j.bytes)}` : ""}{speed > 0 && j.status === "running" ? ` · ${bytes(speed)}/s` : ""}
              </span>
              <span class="pill" class:pill-on={j.status === "done"} class:pill-fail={j.status === "failed" || j.status === "partial"}>
                {statusLabel(j.status)}
              </span>
              {#if j.status === "running"}
                <button type="button" class="btn btn-ghost btn-sm" onclick={() => invoke("gd_job_cancel", { id: j.id })}>
                  {$t("global_dl.cancel")}
                </button>
              {/if}
            </div>
            <div class="job-bar" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100} aria-label={j.title}>
              <div class="job-bar-fill" class:job-bar-active={j.status === "running"} style:width="{pct}%"></div>
            </div>
            <div class="note tabular">
              {$t("global_dl.job_summary", { done: j.done, skipped: j.skipped, handed: j.handed_off, drm: j.drm, failed: j.failed })}
            </div>
            {#each j.items.filter((i) => i.status === "active") as a (a.id)}
              <div class="note tabular">{a.title}{a.bytes ? ` · ${bytes(a.bytes)}` : ""}</div>
            {/each}
            {#each failedItems as f (f.id)}
              <div class="fail">
                <span><strong>{f.title}</strong>: {itemError(f.error)}</span>
                {#if jobOrigins[j.id] && j.status !== "running"}
                  <button type="button" class="btn btn-ghost btn-sm" onclick={() => retryItems(j, [f.id])}>{$t("global_dl.retry")}</button>
                {/if}
              </div>
            {/each}
            {#if protectedItems.length && j.status !== "running"}
              <details class="note">
                <summary>{$t("global_dl.drm_skipped", { count: protectedItems.length })}</summary>
                <ul class="drm-names">
                  {#each protectedItems as p (p.id)}<li>{p.title}</li>{/each}
                </ul>
              </details>
            {/if}
            {#if j.status !== "running"}
              <div class="row">
                {#if j.done + j.skipped > 0}
                  <button type="button" class="btn btn-secondary btn-sm" onclick={() => openFolder(j.out_dir)} title={j.out_dir}>
                    {$t("global_dl.open_folder")}
                  </button>
                {/if}
                {#if j.handed_off > 0}
                  <a class="btn btn-secondary btn-sm" href="/downloads">{$t("global_dl.see_in_downloads")}</a>
                {/if}
                {#if failedItems.length > 0 && jobOrigins[j.id]}
                  <button type="button" class="btn btn-ghost btn-sm" onclick={() => retryItems(j, failedItems.map((f) => f.id))}>
                    {$t("global_dl.retry_failed")}
                  </button>
                {/if}
              </div>
              {#if j.handed_off > 0}
                <p class="note">{$t("global_dl.handed_note", { count: j.handed_off })}</p>
              {/if}
            {/if}
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  {#key marketKey}
    <ConnectorMarket onOpen={openFromMarket} focusId={focusHelper} />
  {/key}

  <details class="advanced card">
    <summary>
      <span class="adv-title">{$t("global_dl.advanced")}</span>
      <span class="note">{$t("global_dl.advanced_hint")}</span>
    </summary>

    <div class="adv-body">
      <div class="row">
        <span class="pill" class:pill-on={browserOpen}>
          {browserOpen ? $t("global_dl.browser_open") : $t("global_dl.browser_closed")}
        </span>
        {#if browserOpen}
          <button type="button" class="btn btn-secondary btn-sm" onclick={stopBrowser} disabled={busy === "browser"}>{$t("global_dl.close_browser")}</button>
        {:else}
          <button type="button" class="btn btn-secondary btn-sm" onclick={startBrowser} disabled={busy === "browser"}>
            {busy === "browser" ? $t("global_dl.starting") : $t("global_dl.open_browser")}
          </button>
        {/if}
        {#if windowVisible}
          <button type="button" class="btn btn-ghost btn-sm" onclick={hideWindow} disabled={busy === "window"}>{$t("global_dl.hide_window")}</button>
        {:else}
          <button type="button" class="btn btn-ghost btn-sm" onclick={() => showWindow(null)} disabled={busy === "window"}>{$t("global_dl.show_window")}</button>
        {/if}
      </div>
      {#if !browserOpen && installed.length > 0}
        <p class="hint">{$t("global_dl.browser_will_use", { name: installed[0]?.name ?? "" })}</p>
      {/if}

      <form class="urlbar" onsubmit={(e) => { e.preventDefault(); openAdvancedUrl(); }}>
        <label class="sr-only" for="gd-adv-url">{$t("global_dl.open_tab")}</label>
        <input id="gd-adv-url" type="text" bind:value={advancedUrl} placeholder={$t("global_dl.adv_url_placeholder") as string} spellcheck="false" autocomplete="off" />
        <button class="btn btn-secondary" type="submit" disabled={!advancedUrl.trim()}>{$t("global_dl.open_tab")}</button>
      </form>

      <div class="gd-grid">
        <section class="card">
          <header class="card-head">
            <h2>{$t("global_dl.tabs")}</h2>
            <span class="count">{tabs.length}</span>
          </header>
          {#if tabs.length === 0}
            <p class="empty">{$t("global_dl.no_tabs")}</p>
          {:else}
            <ul class="tabs">
              {#each tabs as tab (tab.id)}
                <li class="tab">
                  <div class="tab-copy">
                    <span class="tab-title">{tab.title || host(tab.url)}</span>
                    <span class="tab-url" title={tab.url}>{tab.url}</span>
                  </div>
                  <div class="tab-actions">
                    <button type="button" class="btn btn-secondary btn-sm" onclick={() => resolveTab(tab)} disabled={busy === "find" || tab.url.startsWith("about:") || tab.url.startsWith("chrome")}>
                      {$t("global_dl.find")}
                    </button>
                    <button type="button" class="btn btn-ghost btn-sm" onclick={() => (sniffTab = sniffTab === tab.id ? null : tab.id)} aria-pressed={sniffTab === tab.id}>
                      {$t("global_dl.media")} {sniffed.filter((s) => s.tab_id === tab.id).length}
                    </button>
                    <button type="button" class="btn btn-ghost btn-sm" onclick={() => tabAction("focus", tab)} aria-label={$t("global_dl.focus") as string} title={$t("global_dl.focus") as string}>
                      <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M5 11 11 5M6 5h5v5" /></svg>
                    </button>
                    <button type="button" class="btn btn-ghost btn-sm" onclick={() => tabAction("close", tab)} aria-label={$t("global_dl.close_tab") as string} title={$t("global_dl.close_tab") as string}>
                      <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" /></svg>
                    </button>
                  </div>
                </li>
              {/each}
            </ul>
          {/if}
        </section>

        <section class="card">
          <header class="card-head">
            <h2>{$t("global_dl.sniffed")}</h2>
            {#if sniffTab}
              <button type="button" class="btn btn-ghost btn-sm" onclick={() => (sniffTab = null)}>{$t("global_dl.all_tabs")}</button>
            {/if}
            <button type="button" class="btn btn-ghost btn-sm" onclick={async () => { await invoke("gd_sniffed_clear", { tabId: sniffTab }); sniffed = await invoke("gd_sniffed", { tabId: null }); }}>
              {$t("global_dl.clear")}
            </button>
          </header>
          {#if visibleSniffed.length === 0}
            <p class="empty">{$t("global_dl.no_media")}</p>
          {:else}
            <ul class="sniffed">
              {#each [...visibleSniffed].reverse() as s (s.id)}
                <li>
                  <span class="kind kind-{s.kind}">{kindLabel(s.kind)}</span>
                  <span class="sniff-url" title={s.url}>{shortUrl(s.url)}</span>
                  <span class="size tabular">{bytes(s.size)}</span>
                  <button type="button" class="btn btn-secondary btn-sm" onclick={() => downloadSniffed(s)}>{$t("global_dl.download")}</button>
                </li>
              {/each}
            </ul>
          {/if}
        </section>

        <section class="card">
          <header class="card-head">
            <h2>{$t("global_dl.connectors")}</h2>
            <button type="button" class="btn btn-ghost btn-sm" onclick={addConnector}>{$t("global_dl.add_connector")}</button>
          </header>
          <p class="note">{$t("global_dl.connectors_hint")}</p>
          {#if connectors.some((c) => c.dev)}
            <ul class="connectors">
              {#each connectors.filter((c) => c.dev) as c (c.manifest.id)}
                <li>
                  <div class="tab-copy">
                    <span class="tab-title">{c.manifest.name} <span class="note">{c.manifest.version} · {$t("global_dl.dev")}</span></span>
                    <span class="tab-url" title={c.dir}>{c.dir}</span>
                  </div>
                  <button type="button" class="btn btn-ghost btn-sm" onclick={() => removeDevConnector(c)}>{$t("global_dl.remove")}</button>
                </li>
              {/each}
            </ul>
          {/if}
        </section>
      </div>
    </div>
  </details>
</section>

<style>
  .gd {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
    padding-block: var(--space-3) var(--space-7);
    padding-inline: var(--page-pad-x, var(--space-6));
    max-width: 1120px;
    margin-inline: auto;
    width: 100%;
    box-sizing: border-box;
  }

  .tabular {
    font-variant-numeric: tabular-nums;
  }

  .live-dot {
    width: 7px;
    height: 7px;
    border-radius: var(--radius-full);
    background: var(--success);
    flex-shrink: 0;
  }

  .hero {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
  }

  .hero-row {
    display: flex;
    gap: var(--space-2);
  }

  .input-wrap {
    flex: 1;
    min-width: 0;
    position: relative;
    display: flex;
    align-items: center;
  }

  .input-ic {
    position: absolute;
    inset-inline-start: 12px;
    width: 16px;
    height: 16px;
    color: var(--text-dim);
    pointer-events: none;
  }

  .input-logo {
    position: absolute;
    inset-inline-start: 8px;
    display: inline-flex;
    align-items: center;
    pointer-events: none;
  }

  .input-wrap input {
    width: 100%;
    height: 40px;
    padding-inline: 38px 34px;
    border-radius: var(--input-radius, var(--radius-md));
    border: var(--hairline, 1px) solid var(--input-border, var(--content-border));
    background: var(--surface-sunken, var(--bg));
    color: var(--text);
    font-size: var(--text-base);
    transition: border-color var(--duration-fast) var(--ease-out);
  }

  .input-wrap.has-logo input {
    padding-inline-start: 42px;
  }

  .input-clear {
    position: absolute;
    inset-inline-end: 8px;
    width: 22px;
    height: 22px;
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-full);
    background: var(--fill-2);
    color: var(--text-dim);
    cursor: pointer;
    padding: 0;
  }

  @media (hover: hover) {
    .input-clear:hover {
      background: var(--fill-3);
      color: var(--text);
    }
  }

  .input-clear:focus-visible,
  .input-wrap input:focus-visible,
  .urlbar input:focus-visible,
  .course-search:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
    border-color: var(--accent);
  }

  .hero-btn {
    flex-shrink: 0;
    height: 40px;
    padding-inline: 20px;
  }

  .hero-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .chip-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding-inline: 11px;
    border-radius: var(--radius-full);
    border: var(--hairline, 1px) solid var(--content-border);
    background: color-mix(in srgb, var(--fill-2) 60%, transparent);
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
    cursor: pointer;
    transition: background var(--duration-fast) var(--ease-out), color var(--duration-fast) var(--ease-out);
  }

  .chip-btn--ok {
    border-color: color-mix(in srgb, var(--success) 42%, transparent);
    color: var(--text);
  }

  @media (hover: hover) {
    .chip-btn:hover:not(:disabled) {
      background: var(--fill-2);
      color: var(--text);
    }
  }

  .chip-btn:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .chip-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .chip-btn svg {
    width: 13px;
    height: 13px;
  }

  .session-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    background: var(--surface-sunken, var(--fill-1));
    border: var(--hairline, 1px) solid var(--content-border);
  }

  .session-bar--ok {
    background: color-mix(in srgb, var(--success) 10%, var(--surface));
    border-color: color-mix(in srgb, var(--success) 32%, transparent);
  }

  .session-copy {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text);
  }

  .session-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .loading-stage {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-4) var(--space-5);
  }

  .loading-copy {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .loading-copy strong {
    font-size: var(--text-base);
    font-weight: 600;
    color: var(--text);
  }

  .loading-copy .note {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .recovery-card {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-4);
  }

  .recovery-copy {
    flex: 1 1 240px;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .recovery-copy h2 {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-md);
    font-weight: var(--display-weight, 600);
    color: var(--text);
  }

  .recovery-copy p {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-muted);
    line-height: 1.45;
  }

  .loaded-banner {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-lg);
    background: var(--surface);
    border: var(--hairline, 1px) solid var(--content-border);
  }

  .empty-stage {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .empty-hero {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-4) var(--space-5);
    border-radius: var(--radius-lg);
    background: var(--surface);
    border: var(--hairline, 1px) solid var(--content-border);
  }

  .empty-copy {
    flex: 1 1 260px;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .empty-copy h2 {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-lg);
    font-weight: var(--display-weight, 600);
    color: var(--text);
  }

  .empty-copy p {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-muted);
    max-width: 58ch;
  }

  .quick-platforms {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    padding-block-start: var(--space-1);
  }

  .quick-platform-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    height: 36px;
    padding-inline: 10px 14px;
    border-radius: var(--btn-radius, var(--radius-md));
    border: var(--hairline, 1px) solid var(--content-border);
    background: var(--pane-bg, var(--bg));
    color: var(--text);
    font: inherit;
    font-size: var(--text-sm);
    font-weight: 600;
    cursor: pointer;
    transition: background var(--duration-fast) var(--ease-out), border-color var(--duration-fast) var(--ease-out), transform var(--duration-fast) var(--ease-out);
  }

  @media (hover: hover) {
    .quick-platform-btn:hover:not(:disabled) {
      background: var(--surface-hi, var(--fill-1));
      border-color: var(--border-strong, var(--accent));
    }
  }

  .quick-platform-btn:active:not(:disabled) {
    transform: scale(var(--btn-press-scale, 0.98));
  }

  .quick-platform-btn.active {
    border-color: color-mix(in srgb, var(--accent) 50%, var(--content-border));
  }

  .quick-platform-btn:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .how-strip {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--space-3);
  }

  @media (max-width: 720px) {
    .how-strip {
      grid-template-columns: 1fr;
    }
  }

  .how-card {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-lg);
    background: color-mix(in srgb, var(--surface) 80%, transparent);
    border: var(--hairline, 1px) solid var(--content-border);
  }

  .how-card strong {
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-muted);
    line-height: 1.4;
  }

  .how-step {
    width: 26px;
    height: 26px;
    border-radius: var(--radius-full);
    display: grid;
    place-items: center;
    flex-shrink: 0;
    font-family: var(--font-display);
    font-size: var(--text-xs);
    font-weight: 700;
    background: color-mix(in srgb, var(--accent) 16%, var(--surface));
    color: var(--accent-text, var(--accent));
    border: var(--hairline, 1px) solid color-mix(in srgb, var(--accent) 32%, transparent);
  }

  .library {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .library-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .library-id {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
  }

  .library-copy h2 {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-lg);
    font-weight: var(--display-weight, 600);
  }

  .library-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .course-search {
    width: 210px;
    height: var(--control-h, 28px);
    padding-inline: 10px;
    border-radius: var(--radius-md);
    border: var(--hairline, 1px) solid var(--content-border);
    background: var(--surface);
    color: var(--text);
    font-size: var(--text-xs);
  }

  .courses-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(252px, 1fr));
    gap: var(--space-3);
  }

  .logs-wrap {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    align-items: flex-start;
  }

  .pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: var(--text-xs);
    font-weight: 600;
    padding: 2px 10px;
    border-radius: var(--radius-full);
    background: var(--fill-2);
    color: var(--text-dim);
    white-space: nowrap;
  }

  .pill-fail {
    background: color-mix(in srgb, var(--error) 18%, transparent);
    color: var(--error);
  }

  .pill-on {
    background: color-mix(in srgb, var(--success) 20%, transparent);
    color: var(--text);
  }

  .callout h2,
  .error h2 {
    font-size: var(--text-base);
    margin: 0 0 var(--space-1);
  }

  .callout p,
  .error p {
    margin: 0 0 var(--space-3);
    font-size: var(--text-sm);
    color: var(--text-muted);
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: var(--text-xs);
    color: var(--text-dim);
  }

  select {
    background: var(--surface);
    color: var(--text);
    border: var(--hairline, 1px) solid var(--content-border);
    border-radius: var(--radius-md);
    padding: 4px 8px;
    font-size: var(--text-sm);
  }

  .ok {
    margin: var(--space-3) 0 var(--space-2);
    font-size: var(--text-sm);
    color: var(--text);
  }

  .error {
    background: color-mix(in srgb, var(--error) 10%, var(--surface));
  }

  .error p {
    color: var(--text);
  }

  .details {
    margin-block-start: var(--space-2);
    font-size: var(--text-xs);
    color: var(--text-dim);
  }

  .details code {
    display: block;
    margin-block-start: var(--space-1);
    white-space: pre-wrap;
    word-break: break-word;
  }

  .hint {
    margin: 0;
    color: var(--text-dim);
    font-size: var(--text-xs);
  }

  .sub {
    font-size: var(--text-base);
    margin: 0 0 var(--space-1);
  }

  .tips {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-block: var(--space-2) 0;
  }

  .tips li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    font-size: var(--text-sm);
  }

  .soft {
    font-size: var(--text-sm);
    color: var(--text-dim);
  }

  .soft summary,
  .advanced summary {
    cursor: pointer;
  }

  .urlbar {
    display: flex;
    gap: var(--space-2);
  }

  .urlbar input {
    flex: 1;
    min-width: 0;
    padding: 8px 12px;
    border-radius: var(--radius-md);
    border: var(--hairline, 1px) solid var(--content-border);
    background: var(--surface);
    color: var(--text);
    font-size: var(--text-sm);
  }

  .advanced summary {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    list-style: none;
  }

  .advanced summary::before {
    content: "";
    width: 8px;
    height: 8px;
    flex-shrink: 0;
    background: var(--text-dim);
    clip-path: polygon(25% 10%, 80% 50%, 25% 90%);
    transition: transform var(--duration-fast) var(--ease-out);
  }

  .advanced[open] summary::before {
    transform: rotate(90deg);
  }

  .advanced summary:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .adv-title {
    font-weight: 600;
    font-size: var(--text-base);
  }

  .adv-body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin-block-start: var(--space-3);
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
    white-space: nowrap;
  }

  .gd-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
    gap: var(--space-3);
    align-items: start;
  }

  .card {
    background: var(--surface);
    border: var(--hairline, 1px) solid var(--content-border);
    border-radius: var(--radius-lg);
    padding: var(--space-3) var(--space-4);
    min-width: 0;
  }

  .card-head {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-block-end: var(--space-2);
  }

  .card-head h2 {
    font-size: var(--text-base);
    margin: 0;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .count,
  .note,
  .size {
    color: var(--text-dim);
    font-size: var(--text-xs);
  }

  .empty {
    color: var(--text-muted);
    font-size: var(--text-sm);
    margin: var(--space-2) 0;
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .tabs li,
  .connectors li {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding-block: 6px;
    border-block-start: var(--hairline, 1px) solid var(--content-border);
  }

  .tabs li:first-child,
  .connectors li:first-child {
    border-block-start: none;
  }

  .tab-copy {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
  }

  .tab-title {
    font-size: var(--text-sm);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tab-url {
    font-size: var(--text-xs);
    color: var(--text-dim);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tab-actions {
    display: flex;
    gap: 4px;
    flex-shrink: 0;
  }

  .sniffed {
    max-height: 320px;
    overflow: auto;
  }

  .sniffed li {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding-block: 4px;
    font-size: var(--text-xs);
  }

  .sniff-url {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--font-mono);
  }

  .kind {
    font-size: var(--text-caption);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    padding: 1px 6px;
    border-radius: var(--radius-sm);
    background: var(--fill-2);
    color: var(--text-dim);
    flex-shrink: 0;
  }

  .kind-hls,
  .kind-dash,
  .kind-video {
    background: color-mix(in srgb, var(--blue, var(--info)) 18%, transparent);
  }

  .kind-subtitle {
    background: color-mix(in srgb, var(--purple, var(--accent)) 18%, transparent);
  }

  .kind-file,
  .kind-document {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
  }

  .logs {
    width: 100%;
    max-height: 160px;
    overflow: auto;
    font-size: var(--text-xs);
    background: var(--fill-2);
    padding: var(--space-2);
    border-radius: var(--radius-md);
    white-space: pre-wrap;
    margin: 0;
  }

  .job {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-block: var(--space-3);
    border-block-start: var(--hairline, 1px) solid var(--content-border);
  }

  .job:first-child {
    border-block-start: none;
  }

  .job-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .job-row .tab-title {
    flex: 1;
    font-weight: 600;
  }

  .job-bar {
    width: 100%;
    height: 6px;
    border-radius: var(--radius-full);
    background: var(--fill-2);
    overflow: hidden;
  }

  .job-bar-fill {
    height: 100%;
    border-radius: var(--radius-full);
    background: var(--accent);
    transition: width 220ms var(--ease-out, ease);
  }

  .job-bar-active {
    background: linear-gradient(90deg, var(--accent), color-mix(in srgb, var(--accent) 62%, var(--pane-bg, white)), var(--accent));
    background-size: 200% 100%;
    animation: job-flow 1.4s linear infinite;
  }

  @keyframes job-flow {
    from { background-position: 200% 0; }
    to { background-position: -200% 0; }
  }

  .drm-names {
    margin: var(--space-1) 0 0;
    padding-inline-start: var(--space-4);
  }

  .fail {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    font-size: var(--text-xs);
    color: var(--error);
  }

  @media (prefers-reduced-motion: reduce) {
    .job-bar-active {
      animation: none;
    }
    .quick-platform-btn,
    .chip-btn,
    .advanced summary::before {
      transition: none;
    }
  }
</style>
