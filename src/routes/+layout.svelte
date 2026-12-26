<script lang="ts">
  import "../app.css";
  import { syncDocumentHiddenClass } from "$lib/visibility";
  import { startNativeAgentBridge } from "$lib/native-agent/bridge";
  onMount(() => {
    const stopHidden = syncDocumentHiddenClass();
    document.documentElement.setAttribute("data-shell", "mac");
    document.documentElement.setAttribute("data-platform", isMac() ? "macos" : "other");
    let disposed = false;
    let stop: (() => void) | undefined;
    // WHY: Defer native agent bridge setup until after first paint so boot stays instant.
    const timer = setTimeout(() => {
      if (disposed || computerWindow) return;
      startNativeAgentBridge().then((cleanup) => {
        if (disposed) cleanup();
        else stop = cleanup;
      }).catch(() => {});
    }, 0);
    return () => {
      disposed = true;
      clearTimeout(timer);
      stop?.();
      stopHidden();
    };
  });
  onMount(() => {
    setSettingsLocaleApplier(async (language) => {
      await loadTranslations(language, page.url.pathname);
      locale.set(language);
    });
    const stopSync = startSettingsSync();
    return () => { stopSync(); setSettingsLocaleApplier(null); };
  });

  import "$lib/style/queue-kinds.css";
  import { page } from "$app/state";
  import { isMac } from "$lib/platform";
  import { afterNavigate, goto } from "$app/navigation";
  import { holdFocusUntilNavigated, releaseFocusAfterNavigation } from "$lib/settings-navigation";
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { initDownloadListener } from "$lib/stores/download-listener";
  import { getCounts } from "$lib/stores/download-store.svelte";
  import { getSettings, getSettingsLoadState, loadSettings, updateSettings, setSettingsLocaleApplier, startSettingsSync } from "$lib/stores/settings-store.svelte";
  import { queueExternalPrefill, type ExternalUrlEvent } from "$lib/stores/external-url-store.svelte";
  import Toast from "#components/toast/Toast.svelte";
  import NativeAgentActivity from "#components/agents/NativeAgentActivity.svelte";
  import ToolAskPrompt from "#components/shell/ToolAskPrompt.svelte";
  import McpAuthPrompt from "#components/agents/McpAuthPrompt.svelte";
  import AppSidebar from "#components/shell/AppSidebar.svelte";
  import AppToolbar from "#components/shell/AppToolbar.svelte";
  import CommandPalette from "#components/shell/CommandPalette.svelte";
  import DownloadStatusBar from "#components/download/DownloadStatusBar.svelte";
  import { shellLayout } from "$lib/stores/shell-layout.svelte";
  import { isCommandPaletteOpen, setCommandPaletteItems } from "$lib/stores/command-palette-store.svelte";
  import { accountPaletteItems, activateAccount, getAccounts } from "$lib/stores/agent-accounts-store.svelte";
  import { refreshUpdateInfo } from "$lib/stores/update-store.svelte";
  import { startClipboardMonitor, stopClipboardMonitor, onClipboardUrl } from "$lib/stores/clipboard-monitor";
  import { readText } from "@tauri-apps/plugin-clipboard-manager";
  import { getChangelogVisible, initChangelog } from "$lib/stores/changelog-store.svelte";
  import { createModalTriggers } from "$lib/shell/modal-triggers.svelte";
  import { needsOnboarding } from "$lib/stores/onboarding-store.svelte";
  import { getMissingEngineTools, refreshEngineStatus } from "$lib/stores/dependency-store.svelte";
  import { installationError } from "$lib/engine-dependencies";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import { rawTranslations, t, locale, isRtlLocale, loadTranslations } from "$lib/i18n";
  import { trayStrings } from "$lib/tray-strings";
  import { usageTrayStrings } from "$lib/usage-tray-strings";
  import { agentPrompts } from "$lib/agent-prompts";
  import { llmNotifyStrings } from "$lib/llm-notify-strings";
  import { focusPayload } from "$lib/ui-focus.svelte";
  import { get } from "svelte/store";
  import { splitLink } from "$lib/home/plural";
  import { visibleCoreNav } from "$lib/nav-config";
  import { paletteNavEntries } from "$lib/command-palette-nav";
  import { SUPERPOWERS } from "$lib/superpowers/catalog";
  import { currentPins, pinnedNavItems } from "$lib/superpowers/pins";
  import { isBareWindow, isComputerWindow } from "$lib/bare-window";
  import type { Snippet } from "svelte";

  holdFocusUntilNavigated();
  afterNavigate(() => { setTimeout(releaseFocusAfterNavigation, 0); });


  async function showTools() {
    try {
      await updateSettings({ appearance: { downloads_only: false } });
    } catch (e) {
      showToast("error", typeof e === "string" ? e : get(t)("settings.dependencies.load_failed"));
    }
  }

  let coreNavItems = $derived(
    visibleCoreNav({
      downloadsOnly: getSettings()?.appearance?.downloads_only ?? false,
      worldEnabled: getSettings()?.world?.enabled ?? true,
    }),
  );

  const SUPERPOWER_TOGGLES = SUPERPOWERS.filter((entry) => entry.settingsKey);

  let superpowerEnabled = $derived(
    Object.fromEntries(
      SUPERPOWER_TOGGLES.map((entry) => [entry.id, getSettings()?.[entry.settingsKey!]?.enabled ?? true]),
    ),
  );

  let pinnedNav = $derived(pinnedNavItems(SUPERPOWERS, currentPins(getSettings()?.superpowers?.pinned ?? []), superpowerEnabled));

  let allNav = $derived([...coreNavItems, ...pinnedNav].sort((a, b) => (a.order ?? 50) - (b.order ?? 50)));
  let primaryNav = $derived(allNav.filter((item) => item.group === "primary"));
  let appNav = $derived(allNav.filter((item) => item.group === "app"));

  let engineDismissed = $state(false);
  let missingTools = $derived(getMissingEngineTools());
  let engineInstalling = $state(false);

  async function installEngine() {
    if (engineInstalling) return;
    engineInstalling = true;
    try {
      const deps = await refreshEngineStatus();
      if (!deps) {
        showToast("error", get(t)("settings.dependencies.load_failed"));
        return;
      }
      for (const { name, installed } of deps) {
        if (installed) continue;
        try {
          await invoke("install_dependency", { name });
        } catch (e) {
          showToast("error", installationError(name, e, get(t), false, isMac()));
        }
      }
    } catch {
      showToast("error", get(t)("settings.dependencies.load_failed"));
    } finally {
      await refreshEngineStatus();
      engineInstalling = false;
    }
  }
  $effect(() => {
    if (bareWindow || engineInstalling || missingTools.length === 0) return;
    const again = () => void refreshEngineStatus();
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  });
  let showOnboarding = $derived(needsOnboarding());

  let counts = $derived(getCounts());
  let badgeLabel = $derived(counts.badge > 99 ? "99+" : String(counts.badge));
  let settings = $derived(getSettings());

  let lastSyncedLocaleKey = "";
  $effect(() => {
    if (computerWindow) return;
    const lang = $locale || "en";
    const dict = $rawTranslations;
    const loaded = Boolean(dict && lang in dict);
    const key = `${lang}:${loaded}`;
    if (!loaded || key === lastSyncedLocaleKey) return;
    lastSyncedLocaleKey = key;
    const timer = setTimeout(() => {
      const trayPayload = trayStrings(dict, lang);
      invoke("sync_tray_strings", { strings: trayPayload }).catch(() => {});
      const usagePayload = usageTrayStrings(dict, lang);
      invoke("usage_tray_sync_strings", { strings: usagePayload }).catch(() => {});
      const promptPayload = agentPrompts(dict, lang);
      invoke("sync_llm_prompts", { prompts: promptPayload }).catch(() => {});
      const notifyPayload = llmNotifyStrings(dict, lang);
      invoke("sync_llm_notify_strings", { strings: notifyPayload }).catch(() => {});
    }, 0);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    if (isBareWindow(page.url.pathname)) return;
    invoke("llm_ui_focus", focusPayload(page.url.pathname)).catch(() => {});
  });

  const bareWindow = isBareWindow(page.url.pathname);
  const computerWindow = isComputerWindow(page.url.pathname);
  let isCoreRoute = $derived(
    page.url.pathname === "/" ||
    page.url.pathname.startsWith("/downloads") ||
    page.url.pathname.startsWith("/settings") ||
    page.url.pathname.startsWith("/superpowers") ||
    page.url.pathname.startsWith("/league") ||
    page.url.pathname.startsWith("/music") ||
    page.url.pathname.startsWith("/video") ||
    page.url.pathname.startsWith("/youtube") ||
    page.url.pathname.startsWith("/washmybelly") ||
    page.url.pathname.startsWith("/computers") ||
    page.url.pathname.startsWith("/read") ||
    page.url.pathname.startsWith("/converter") ||
    page.url.pathname.startsWith("/pdf") ||
    page.url.pathname.startsWith("/gallery") ||
    page.url.pathname.startsWith("/photos") ||
    page.url.pathname.startsWith("/cutout") ||
    page.url.pathname.startsWith("/branding") ||
    page.url.pathname.startsWith("/palette") ||
    page.url.pathname.startsWith("/fonts") ||
    page.url.pathname.startsWith("/icons") ||
    page.url.pathname.startsWith("/motion") ||
    page.url.pathname.startsWith("/board") ||
    page.url.pathname.startsWith("/components") ||
    page.url.pathname.startsWith("/capture") ||
    page.url.pathname.startsWith("/studio") ||
    page.url.pathname.startsWith("/dictation") ||
    page.url.pathname.startsWith("/phonechat") ||
    page.url.pathname.startsWith("/guildchat") ||
    page.url.pathname === "/shortpost" ||
    page.url.pathname.startsWith("/photofeed") ||
    page.url.pathname.startsWith("/clipfeed") ||
    page.url.pathname.startsWith("/forums") ||
    page.url.pathname.startsWith("/pinboard") ||
    page.url.pathname.startsWith("/codehub") ||
    page.url.pathname.startsWith("/devtools") ||
    page.url.pathname.startsWith("/pack") ||
    page.url.pathname.startsWith("/scrape") ||
    /^\/api(\/|$)/.test(page.url.pathname) ||
    page.url.pathname.startsWith("/transfer") ||
    page.url.pathname.startsWith("/research") ||
    page.url.pathname.startsWith("/community"),
  );

  let isFlushRoute = $derived(
    page.url.pathname === "/" ||
    page.url.pathname.startsWith("/music") ||
    page.url.pathname.startsWith("/video") ||
    page.url.pathname.startsWith("/youtube") ||
    page.url.pathname.startsWith("/read") ||
    page.url.pathname.startsWith("/downloads") ||
    page.url.pathname.startsWith("/washmybelly") ||
    page.url.pathname.startsWith("/settings"),
  );

  let MusicHost = $state<any>(null);
  let TubeHost = $state<any>(null);
  let ReadHost = $state<any>(null);
  let DebugPanel = $state<any>(null);
  let OnboardingWizard = $state<any>(null);
  let ChangelogDialog = $state<any>(null);
  let ConfirmCloseDialog = $state<any>(null);
  let WmbApprovalPrompt = $state<any>(null);
  let ConnectPrompt = $state<any>(null);
  let TelegramApprovalPrompt = $state<any>(null);
  let SocialApprovalPrompt = $state<any>(null);
  let ShortcutsDialog = $state<any>(null);
  let LegalDialog = $state<any>(null);
  let RecoveryDialog = $state<any>(null);

  const modalTriggers = createModalTriggers({
    getPathname: () => page.url.pathname,
    navigate: (href) => { void goto(href); },
    wmbEnabled: () => getSettings()?.washmybelly?.enabled ?? true,
    telegramEnabled: () => getSettings()?.telegram?.enabled ?? true,
  });

  let loadingModals = new Set<string>();
  function ensureModal(key: string, loader: () => Promise<{ default: any }>, assign: (c: any) => void) {
    if (loadingModals.has(key)) return;
    loadingModals.add(key);
    loader()
      .then((m) => assign(m.default))
      .catch(() => loadingModals.delete(key));
  }

  $effect(() => {
    if (bareWindow) return;
    if (showOnboarding && !OnboardingWizard) {
      ensureModal("onboarding", () => import("#components/onboarding/OnboardingWizard.svelte"), (c) => { OnboardingWizard = c; });
    }
    if (getChangelogVisible() && !ChangelogDialog) {
      ensureModal("changelog", () => import("#components/dialog/ChangelogDialog.svelte"), (c) => { ChangelogDialog = c; });
    }
    if (settings?.onboarding_completed && !settings?.legal_acknowledged && !LegalDialog) {
      ensureModal("legal", () => import("#components/dialog/LegalDialog.svelte"), (c) => { LegalDialog = c; });
    }
    if (modalTriggers.state.wmbRequested && (settings?.washmybelly?.enabled ?? true) && !WmbApprovalPrompt) {
      ensureModal("wmb", () => import("#components/washmybelly/ApprovalPrompt.svelte"), (c) => { WmbApprovalPrompt = c; });
    }
    if (modalTriggers.state.connectRequested && !ConnectPrompt) {
      ensureModal("connect", () => import("#components/agents/ConnectPrompt.svelte"), (c) => { ConnectPrompt = c; });
    }
    if (modalTriggers.state.telegramRequested && (settings?.telegram?.enabled ?? true) && !TelegramApprovalPrompt) {
      ensureModal("telegram", () => import("$lib/telegram/ApprovalPrompt.svelte"), (c) => { TelegramApprovalPrompt = c; });
    }
    if (modalTriggers.state.socialRequested && !SocialApprovalPrompt) {
      ensureModal("social", () => import("$lib/social/ApprovalPrompt.svelte"), (c) => { SocialApprovalPrompt = c; });
    }
    if (modalTriggers.state.confirmCloseRequested && !ConfirmCloseDialog) {
      ensureModal("confirmClose", () => import("#components/dialog/ConfirmCloseDialog.svelte"), (c) => { ConfirmCloseDialog = c; });
    }
    if (modalTriggers.state.shortcutsRequested && !ShortcutsDialog) {
      ensureModal("shortcuts", () => import("#components/dialog/ShortcutsDialog.svelte"), (c) => { ShortcutsDialog = c; });
    }
    if (modalTriggers.state.recoveryRequested && !RecoveryDialog) {
      ensureModal("recovery", () => import("#components/dialog/RecoveryDialog.svelte"), (c) => { RecoveryDialog = c; });
    }
    const path = page.url.pathname;
    if (path.startsWith("/music") && (settings?.music?.enabled ?? true) && !MusicHost) {
      ensureModal("musicHost", () => import("#components/music/MusicHost.svelte"), (c) => { MusicHost = c; });
    }
    if (path.startsWith("/youtube") && (settings?.tube?.enabled ?? true) && !TubeHost) {
      ensureModal("tubeHost", () => import("#components/tube/TubeHost.svelte"), (c) => { TubeHost = c; });
    }
    if (path.startsWith("/read") && (settings?.read?.enabled ?? true) && !ReadHost) {
      ensureModal("readHost", () => import("#components/read/ReadHost.svelte"), (c) => { ReadHost = c; });
    }
  });

  function handleExternalUrlEvent(event: Omit<ExternalUrlEvent, "id">) {
    if (event.action === "prefill") {
      queueExternalPrefill(event);
      showToast("info", $t("toast.external_url_ready"));
      if (page.url.pathname !== "/") {
        goto("/");
      }
      return;
    }

    if (event.action === "helper") {
      goto(`/global?helper=${encodeURIComponent(event.url)}`);
      return;
    }

    if (event.action === "queued") {
      showToast("success", $t("toast.external_url_queued"));
    }
  }

  onMount(() => {
    if (bareWindow) return;
    let disposed = false;
    let stopDownloads: (() => void) | undefined;
    initDownloadListener().then(stop => {
      if (disposed) stop(); else stopDownloads = stop;
    }).catch(() => {});
    if (!getSettings()) {
      let attempts = 0;
      const retry = () => {
        if (disposed || getSettings() || attempts >= 5) return;
        if (getSettingsLoadState().kind === "loading") { setTimeout(retry, 1000); return; }
        attempts += 1;
        loadSettings().catch(() => setTimeout(retry, 1000 * attempts));
      };
      setTimeout(retry, 500);
    }

    const stopModalTriggers = modalTriggers.start();
    if (import.meta.env.DEV) {
      import("#components/debug/DebugPanel.svelte").then((m) => {
        DebugPanel = m.default;
      });
    }

    invoke<{ reconnectRequired: boolean }>("tool_mcp_access_get").then((info) => {
      if (disposed || !info?.reconnectRequired) return;
      showToast("warning", $t("connect.access.reconnect_notice"), {
        persistent: true,
        actions: [{
          label: $t("settings.agents.connect_title"),
          onClick: () => goto("/settings?tab=ai&section=connect"),
        }],
      });
    }).catch(() => {});

    void refreshEngineStatus();
    refreshUpdateInfo();
    initChangelog();

    let unlistenExternalUrl: (() => void) | null = null;

    listen<Omit<ExternalUrlEvent, "id">>("external-url", (event) => {
      handleExternalUrlEvent(event.payload);
    }).then((un) => {
      if (disposed) { un(); return; }
      unlistenExternalUrl = un;
      invoke<Omit<ExternalUrlEvent, "id">[]>("register_external_frontend")
        .then((events) => {
          for (const event of events) handleExternalUrlEvent(event);
        })
        .catch(() => {});
    });

    let unlistenVideoLink: (() => void) | null = null;
    listen<{ key: string; t: number }>("video-deep-link", (event) => {
      const q = new URLSearchParams({ key: event.payload.key, t: String(event.payload.t ?? 0) });
      void goto(`/video?${q.toString()}`);
    }).then((un) => {
      if (disposed) un();
      else unlistenVideoLink = un;
    });

    let unlistenQuickGoto: (() => void) | null = null;
    listen<string>("quick-panel://goto", (event) => {
      void goto(event.payload);
    }).then((un) => {
      if (disposed) un();
      else unlistenQuickGoto = un;
    });

    return () => {
      disposed = true;
      stopModalTriggers();
      stopDownloads?.();
      if (unlistenExternalUrl) unlistenExternalUrl();
      unlistenVideoLink?.();
      unlistenQuickGoto?.();
    };
  });

  function buildCommandPaletteItems() {
    const tt = get(t);
    const group = tt("command_palette.group_nav");
    const everyNav = visibleCoreNav({ worldEnabled: getSettings()?.world?.enabled ?? true });
    const toolsGroup = tt("nav.superpowers");
    const entries = paletteNavEntries(everyNav, SUPERPOWERS, superpowerEnabled);
    entries.splice(1, 0, {
      id: "nav-mcp",
      href: "/settings?tab=ai&section=connect",
      icon: "settings",
      label: splitLink(tt("home.mcp_hint")).link || tt("settings.agents.connect_title"),
      keywords: "mcp model context protocol server servidor local claude code codex cursor gemini cli agent agente connect conectar",
    });
    const musicAt = entries.findIndex((entry) => entry.id === "nav-music");
    const navItems = entries.map((entry) => ({
      id: entry.id,
      icon: entry.icon,
      label: entry.label ?? tt(entry.labelKey ?? ""),
      group: entry.power ? toolsGroup : group,
      keywords: entry.keywords,
      action: () => goto(entry.href),
    }));
    if (musicAt >= 0) {
      navItems.splice(musicAt + 1, 0, {
        id: "nav-music-stems",
        icon: "music",
        label: tt("music.tools.stems"),
        group: toolsGroup,
        keywords: "karaoke karaokê separar voz vocal instrumental acapella a capella playback stems faixas remover voz tirar voz cantar letra sincronizada vocal remover voice remover instrumental split stems sing along lyrics",
        action: () => goto("/music?tool=stems"),
      });
    }
    setCommandPaletteItems([
      ...navItems,
      ...accountPaletteItems(
        getAccounts().accounts,
        {
          group: tt("settings.rebrand.category.ai"),
          switchTo: (label) => `${tt("agents.accounts.palette_switch")} ${label}`,
          openTab: tt("agents.accounts.title"),
        },
        { activate: (id) => void activateAccount(id), open: () => goto("/settings?tab=ai&section=accounts") },
      ),
      {
        id: "action-paste",
        label: get(t)("command_palette.action_paste"),
        group: get(t)("command_palette.group_action"),
        keywords: "url link add download clipboard prefill",
        action: async () => {
          const text = (await readText().catch(() => null))?.trim();
          if (!text) {
            showToast("info", get(t)("toast.clipboard_empty") as string);
            return;
          }
          queueExternalPrefill({ action: "prefill", url: text, source: "clipboard" });
          goto("/");
        },
      },
    ]);
  }

  let clipboardDetection = $derived(!!settings?.download.clipboard_detection);

  $effect(() => {
    if (bareWindow) return;
    if (!clipboardDetection) {
      stopClipboardMonitor();
      return;
    }
    const offClipboardUrl = onClipboardUrl((clipboardUrl) => {
      queueExternalPrefill({ action: "prefill", url: clipboardUrl, source: "clipboard" });
      showToast("info", $t("toast.clipboard_url_detected") as string);
      if (page.url.pathname !== "/") {
        goto("/");
      }
    });
    startClipboardMonitor();
    return () => {
      offClipboardUrl();
      stopClipboardMonitor();
    };
  });

  $effect(() => {
    document.documentElement.setAttribute("dir", isRtlLocale($locale) ? "rtl" : "ltr");
    document.documentElement.setAttribute("lang", $locale || "en");
  });

  $effect(() => {
    if (!isCommandPaletteOpen()) return;
    void $locale;
    void superpowerEnabled;
    void getAccounts().accounts;
    buildCommandPaletteItems();
  });

  let sidebarCollapsed = $derived(getSettings()?.appearance?.sidebar_collapsed ?? false);

  $effect(() => {
    document.documentElement.setAttribute("data-sidebar", sidebarCollapsed ? "collapsed" : "expanded");
  });

  function toggleSidebar() {
    updateSettings({ appearance: { sidebar_collapsed: !sidebarCollapsed } }).catch(() => {
    });
  }

  let { children }: { children: Snippet } = $props();

</script>

{#if bareWindow}
  {@render children()}
{:else}
<div class="shell" data-reduce-motion={settings?.accessibility?.reduce_motion} data-reduce-transparency={settings?.accessibility?.reduce_transparency}>
  <AppSidebar {primaryNav} {appNav} {badgeLabel} badgeCount={counts.badge} collapsed={sidebarCollapsed} onToggleCollapsed={toggleSidebar}
    onShowTools={getSettings()?.appearance?.downloads_only ? showTools : undefined} />

  <div class="shell-body" style:--shell-bottom-inset={`${shellLayout.bottomInset}px`}>
    <AppToolbar />

    {#if missingTools.length > 0 && !engineDismissed}
      <div class="ytdlp-banner" role="alert">
        <span class="ytdlp-banner-text">
          {#if missingTools.length === 1}
            <bdi dir="ltr">{missingTools[0]}</bdi> · {$t("settings.dependencies.status_missing")}
          {:else}
            {$t("ytdlp_missing_banner.text")}
          {/if}
        </span>
        <div class="ytdlp-banner-actions">
          <button type="button" class="ytdlp-banner-link" onclick={installEngine} disabled={engineInstalling}>
            {#if engineInstalling}<span class="spinner"></span>{/if}
            {$t(engineInstalling ? "ytdlp_missing_banner.installing" : "ytdlp_missing_banner.install")}
          </button>
          <a href="/settings?tab=advanced&section=dependencies" class="btn btn-ghost btn-sm">
            {$t("ytdlp_missing_banner.open_settings")}
          </a>
          <button
            type="button"
            class="ytdlp-banner-close"
            onclick={() => (engineDismissed = true)}
            aria-label={$t("ytdlp_missing_banner.dismiss") as string}
          >
            ✕
          </button>
        </div>
      </div>
    {/if}

    <main id="main-content" class="content">
      <div class="mac-pane" class:mac-pane--flush={isFlushRoute}>
        {#if isCoreRoute}
          <div class="core-shell" class:core-shell--flush={isFlushRoute}>
            {@render children()}
          </div>
        {:else}
          <div class="mac-pane-scroll">
            {@render children()}
          </div>
        {/if}
      </div>
    </main>

    <DownloadStatusBar />
  </div>
</div>
{/if}

{#if !bareWindow}
<Toast />
{#if MusicHost && (settings?.music?.enabled ?? true)}<MusicHost />{/if}
{#if TubeHost && (settings?.tube?.enabled ?? true)}<TubeHost />{/if}
{#if ReadHost && (settings?.read?.enabled ?? true)}<ReadHost />{/if}
<div class="approval-corner">
  <McpAuthPrompt />
  <ToolAskPrompt />
</div>
<NativeAgentActivity />
<CommandPalette />

{#if showOnboarding && OnboardingWizard}
  <OnboardingWizard />
{/if}

{#if DebugPanel}
  <DebugPanel />
{/if}

{#if ChangelogDialog}
  <ChangelogDialog />
{/if}

{#if WmbApprovalPrompt && (getSettings()?.washmybelly?.enabled ?? true)}
  <WmbApprovalPrompt />
{/if}
{#if ConnectPrompt}
  <ConnectPrompt />
{/if}
{#if TelegramApprovalPrompt && (getSettings()?.telegram?.enabled ?? true)}
  <TelegramApprovalPrompt />
{/if}
{#if SocialApprovalPrompt}
  <SocialApprovalPrompt />
{/if}
{#if ConfirmCloseDialog}
  <ConfirmCloseDialog
    initialOpen={modalTriggers.state.confirmCloseRequested}
    initialActiveCount={modalTriggers.state.confirmCloseCount}
  />
{/if}

{#if ShortcutsDialog}
  <ShortcutsDialog bind:isOpen={modalTriggers.state.shortcutsOpen} />
{/if}

{#if LegalDialog}
  <LegalDialog />
{/if}

{#if RecoveryDialog}
  <RecoveryDialog />
{/if}
{/if}

<style>
  .approval-corner {
    position: fixed;
    inset-inline-end: var(--space-5);
    inset-block-end: var(--space-5);
    z-index: 900;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: var(--space-2);
    max-height: calc(100vh - 2 * var(--space-5));
    overflow-y: auto;
    pointer-events: none;
  }
  .approval-corner > :global(*) {
    pointer-events: auto;
  }

  .shell {
    display: flex;
    width: 100vw;
    height: 100vh;
    overflow: hidden;
    background: var(--bg);
    color: var(--text);
  }

  .shell-body {
    padding-block-end: var(--shell-bottom-inset, 0px);
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    height: 100vh;
    overflow: hidden;
  }

  .content {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .core-shell {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    width: 100%;
    margin: 0;
    overflow-y: auto;
  }

  .core-shell--flush {
    padding: 0;
    overflow: hidden;
  }


  .ytdlp-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    margin: 0 var(--pane-inset) var(--space-2) 0;
    padding: var(--space-2) var(--space-2) var(--space-2) var(--space-4);
    background: color-mix(in srgb, var(--warning) 16%, var(--pane-bg));
    color: var(--text);
    border-radius: var(--radius-lg);
    box-shadow: inset 0 0 0 var(--hairline) color-mix(in srgb, var(--warning) 40%, transparent);
    font-size: var(--text-base);
  }

  .ytdlp-banner-text {
    flex: 1;
    font-weight: 500;
  }

  .ytdlp-banner-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .ytdlp-banner-link {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    height: 24px;
    border: none;
    font-family: inherit;
    cursor: pointer;
    font-size: var(--text-sm);
    padding: 0 var(--space-3);
    border-radius: var(--radius-sm);
    background: var(--cta);
    color: var(--on-cta);
    text-decoration: none;
    font-weight: 600;
    box-shadow: none;
  }

  @media (hover: hover) {
    .ytdlp-banner-link:hover {
      background: var(--cta-hover);
    }
  }

  .ytdlp-banner-link:active {
    background: var(--cta-press);
  }

  .ytdlp-banner-link:disabled {
    opacity: 0.7;
    cursor: default;
  }

  .ytdlp-banner-link:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .ytdlp-banner-close {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    background: none;
    border: none;
    border-radius: var(--radius-sm);
    color: var(--text-muted);
    cursor: pointer;
    padding: 0;
  }

  @media (hover: hover) {
    .ytdlp-banner-close:hover {
      background: var(--fill-2);
      color: var(--text);
    }
  }
</style>
