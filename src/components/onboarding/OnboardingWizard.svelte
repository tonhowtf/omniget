<script lang="ts">
  import { onMount, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { open as openShell } from "@tauri-apps/plugin-shell";
  import { open } from "@tauri-apps/plugin-dialog";
  import { goto } from "$app/navigation";
  import { t, locale, loadTranslations } from "$lib/i18n";
  import { radioKeydown } from "$lib/radio-group";
  import { trackFocusReplacement } from "$lib/focus-replacement";
  import {
    getAppearancePresentation,
    getSettings,
    updateSettings,
  } from "$lib/stores/settings-store.svelte";
  import { completeOnboarding } from "$lib/stores/onboarding-store.svelte";
  import { refreshEngineStatus } from "$lib/stores/dependency-store.svelte";
  import { installationError } from "$lib/engine-dependencies";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import { isMac, shortcut } from "$lib/platform";
  import LoopMascot from "#components/mascot/LoopMascot.svelte";
  import PlatformLogo from "#components/global/PlatformLogo.svelte";
  import Toast from "#components/toast/Toast.svelte";
  import type { MarketView } from "$lib/global/connector-market";

  const INTENTS = ["downloads", "courses", "agent"] as const;
  type Intent = (typeof INTENTS)[number];
  type DesignId = "omniget" | "tonho" | "editorial" | "precision" | "paper-ink";
  const MODES = [["system", "onboarding.v2.mode_auto"], ["light", "onboarding.theme_light"], ["dark", "onboarding.theme_dark"]] as const;
  const MODE_IDS = MODES.map(([id]) => id);
  type ThemeMode = (typeof MODE_IDS)[number];
  type LoginProfile = { dir: string; name: string; email: string | null };
  type LoginSource = { id: string; name: string; profiles: LoginProfile[]; running: boolean };
  type CodingTool = { id: string; name: string; installed: boolean; connected: boolean; skill: boolean };
  type BrowserExtStatus = {
    browser: string;
    supported: boolean;
    bundled_version: string | null;
    installable: boolean;
    install_hint_key: string;
    store_url: string | null;
    zip_url?: string | null;
  };

  const LANGUAGES: [string, string][] = [
    ["en", "English"],
    ["pt", "Português"],
    ["es", "Español"],
    ["ru", "Русский"],
    ["zh", "中文"],
    ["zh-TW", "繁體中文"],
    ["ja", "日本語"],
    ["it", "Italiano"],
    ["fr", "Français"],
    ["el", "Ελληνικά"],
    ["fa", "فارسی"],
    ["lo", "ລາວ"],
  ];

  const DESIGNS: { id: DesignId; nameKey: string }[] = [
    { id: "omniget", nameKey: "settings.appearance.designs.omniget.name" },
    { id: "tonho", nameKey: "settings.appearance.designs.tonho.name" },
    { id: "editorial", nameKey: "settings.appearance.designs.editorial.name" },
    { id: "precision", nameKey: "settings.appearance.designs.precision.name" },
    { id: "paper-ink", nameKey: "settings.appearance.designs.paper_ink.name" },
  ];

  const DESIGN_IDS = DESIGNS.map(({ id }) => id);
  const CORE_COURSE_HELPERS = ["udemy", "hotmart"] as const;

  let step = $state<1 | 2>(1);
  let intent = $state<Intent>("downloads");
  let dialogEl = $state<HTMLDialogElement | null>(null);

  let settings = $derived(getSettings());
  let appearance = $derived(getAppearancePresentation());
  let activeDesign = $derived((appearance.preset || "omniget") as DesignId);
  let activeMode = $derived((appearance.mode || "system") as ThemeMode);
  let previewMode = $derived(appearance.resolvedMode);

  const STEP_COUNT = 2;
  let progress = $derived((step / STEP_COUNT) * 100);
  let stepLabel = $derived($t("onboarding.step_of", { current: step, total: STEP_COUNT }) as string);

  // Background pre-flight state (started at t = 0ms, non-blocking).
  let engineState = $state<"checking" | "installing" | "ready" | "error">("checking");
  let engineError = $state("");
  let browserSources = $state<LoginSource[]>([]);
  let boundBrowser = $state<string | null>(null);
  let bindingBrowser = $state<string | null>(null);
  let browserExtensions = $state<BrowserExtStatus[]>([]);
  let extExportedPath = $state<string | null>(null);
  let extBusy = $state(false);
  let extPaired = $state(false);
  let codingTools = $state<CodingTool[]>([]);
  let connectingTool = $state<string | null>(null);
  let testPrompt = $state("");
  let copiedPrompt = $state(false);
  let helperState = $state<Record<string, "checking" | "installing" | "ready" | "error">>({
    udemy: "checking",
    hotmart: "checking",
  });
  let finishing = $state(false);
  let destroyed = false;

  let installedTools = $derived(codingTools.filter((tool) => tool.installed));
  let primaryExtBrowser = $derived(
    browserExtensions.find((e) => e.installable)?.browser ?? browserExtensions[0]?.browser ?? "chrome",
  );
  let outputDir = $derived(settings?.download.default_output_dir ?? "");

  $effect(() => {
    if (dialogEl && !dialogEl.open) {
      dialogEl.showModal();
    }
  });

  onMount(() => {
    void preflightEngine();
    void preflightBrowsers();
    void preflightAgents();
    void preflightExtensions();
    return () => {
      destroyed = true;
    };
  });

  async function preflightEngine() {
    engineState = "checking";
    engineError = "";
    try {
      const deps = await refreshEngineStatus();
      if (destroyed) return;
      if (!deps) {
        engineState = "error";
        return;
      }
      const missing = deps.filter((d) => !d.installed);
      if (missing.length === 0) {
        engineState = "ready";
        return;
      }
      engineState = "installing";
      for (const dep of missing) {
        if (destroyed) return;
        try {
          await invoke("install_dependency", { name: dep.name });
        } catch (e) {
          engineError ||= installationError(dep.name, e, $t, false, isMac());
        }
      }
      const updated = await refreshEngineStatus();
      if (destroyed) return;
      engineState = updated && updated.every((d) => d.installed) ? "ready" : "error";
    } catch (e) {
      if (destroyed) return;
      engineState = "error";
      engineError = typeof e === "string" ? e : String(e);
    }
  }

  async function preflightBrowsers() {
    try {
      const res = await invoke<{ sources: LoginSource[]; imported: { from: string; profile: string } | null }>(
        "gd_browser_sources",
      );
      if (destroyed) return;
      browserSources = res.sources ?? [];
      if (res.imported?.from) {
        boundBrowser = res.imported.from;
      }
    } catch {}
  }

  async function preflightAgents() {
    try {
      const [tools, prompt] = await Promise.all([
        invoke<CodingTool[]>("connect_tools").catch(() => [] as CodingTool[]),
        invoke<string>("connect_prompt").catch(() => ""),
      ]);
      if (destroyed) return;
      codingTools = tools;
      testPrompt = prompt;
    } catch {}
  }

  async function preflightExtensions() {
    try {
      const exts = await invoke<BrowserExtStatus[]>("browser_extension_status");
      if (!destroyed) browserExtensions = exts ?? [];
    } catch {}
  }

  async function ensureCoreCourseHelpers() {
    try {
      const market = await invoke<MarketView>("gd_market_list", { refresh: false });
      if (destroyed) return;
      for (const id of CORE_COURSE_HELPERS) {
        const entry = market.entries.find((e) => e.id === id);
        if (!entry || entry.state !== "not_installed") {
          helperState = { ...helperState, [id]: "ready" };
          continue;
        }
        if (!entry.compatible) {
          helperState = { ...helperState, [id]: "error" };
          continue;
        }
        helperState = { ...helperState, [id]: "installing" };
        try {
          await invoke("gd_market_install", { id });
          if (!destroyed) helperState = { ...helperState, [id]: "ready" };
        } catch {
          if (!destroyed) helperState = { ...helperState, [id]: "error" };
        }
      }
    } catch {
      if (!destroyed) {
        helperState = { udemy: "ready", hotmart: "ready" };
      }
    }
  }

  $effect(() => {
    if (step === 2 && intent === "courses") {
      void ensureCoreCourseHelpers();
    }
  });

  async function changeLanguage(e: Event) {
    const value = (e.target as HTMLSelectElement).value;
    await updateSettings({ appearance: { language: value } });
    await loadTranslations(value, "/");
    locale.set(value);
  }

  function pickDesign(id: DesignId) {
    void updateSettings({ appearance: { preset: id } });
  }

  function pickMode(mode: ThemeMode) {
    void updateSettings({ appearance: { mode } });
  }

  async function chooseFolder() {
    const selected = await open({
      directory: true,
      title: $t("onboarding.folder_title") as string,
    });
    if (typeof selected === "string" && selected) {
      await updateSettings({ download: { default_output_dir: selected } });
    }
  }

  async function setupAction(button: HTMLButtonElement, run: () => Promise<void>, replacement: string) {
    const row = button.closest("li, .ready-card");
    const finishFocus = trackFocusReplacement(button);
    try {
      await run();
    } finally {
      if (finishFocus) {
        await tick();
        finishFocus(row?.querySelector<HTMLElement>(replacement) ?? null);
      }
    }
  }

  async function bindBrowserSession(source: LoginSource) {
    if (bindingBrowser) return;
    bindingBrowser = source.id;
    try {
      const profile = source.profiles[0]?.dir ?? null;
      const res = await invoke<{ from: string; profile: string }>("gd_browser_import", {
        source: source.id,
        profile,
      });
      boundBrowser = res.from || source.name;
      showToast("success", $t("onboarding.v2.browser_bound", { name: boundBrowser }) as string);
    } catch (e) {
      showToast("error", typeof e === "string" ? e : String(e));
    } finally {
      bindingBrowser = null;
    }
  }

  async function installAndPairExtension() {
    if (extBusy) return;
    extBusy = true;
    try {
      const zip = browserExtensions.find((e) => e.browser === primaryExtBrowser && !e.installable)?.zip_url;
      if (zip) {
        await openShell(zip);
        await invoke("bridge_open_pairing").catch(() => {});
        showToast("info", $t("settings.browser_ext.zip_help") as string);
        return;
      }
      const exported = await invoke<{ path: string }>("browser_extension_export", {
        browser: primaryExtBrowser,
      });
      extExportedPath = exported.path;
      await invoke("bridge_open_pairing").catch(() => {});
      extPaired = true;
      showToast("success", $t("onboarding.v2.ext_ready_toast") as string);
    } catch (e) {
      showToast("error", typeof e === "string" ? e : String(e));
    } finally {
      extBusy = false;
    }
  }

  async function openExtensionFolder() {
    if (!extExportedPath) return;
    await invoke("browser_extension_open_folder", { path: extExportedPath }).catch(() => {});
  }

  async function connectCodingTool(tool: CodingTool) {
    if (connectingTool) return;
    connectingTool = tool.id;
    try {
      await invoke("tool_mcp_set_enabled", { enabled: true }).catch(() => {});
      const result = await invoke<{ message: string }>("connect_tool", {
        client: tool.id,
        workspace: null,
        agents: false,
        approvals: false,
        browser: false,
      });
      codingTools = codingTools.map((item) =>
        item.id === tool.id ? { ...item, connected: true } : item,
      );
      showToast("success", result.message);
    } catch (e) {
      showToast("error", typeof e === "string" ? e : String(e));
    } finally {
      connectingTool = null;
    }
  }

  async function copyTestPrompt() {
    const prompt = testPrompt.trim() || ($t("onboarding.v2.mcp_test_prompt_fallback") as string);
    try {
      await navigator.clipboard.writeText(prompt);
      copiedPrompt = true;
      setTimeout(() => { copiedPrompt = false; }, 1800);
    } catch {}
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.isComposing || e.keyCode === 229 || e.altKey || e.metaKey || e.ctrlKey) return;
    const tag = (e.target as HTMLElement | null)?.tagName;
    if (tag === "SELECT" || tag === "INPUT" || tag === "TEXTAREA") return;
    if (step === 1) {
      if (e.key === "1" || e.key === "2" || e.key === "3") {
        e.preventDefault();
        const index = Number(e.key) - 1;
        intent = INTENTS[index];
        dialogEl?.querySelectorAll<HTMLElement>(".intent-card")[index]?.focus();
      } else if (e.key === "Enter" && tag !== "BUTTON") {
        e.preventDefault();
        void showStep(2);
      }
    }
  }

  async function showStep(next: 1 | 2) {
    step = next;
    await tick();
    dialogEl?.querySelector<HTMLElement>("#onboarding-heading")?.focus();
  }

  async function finish() {
    if (finishing) return;
    finishing = true;
    try {
      await updateSettings({ appearance: { downloads_only: false } }).catch(() => {});
      if (intent === "agent") {
        await invoke("tool_mcp_set_enabled", { enabled: true }).catch(() => {});
      }
      await completeOnboarding();
      if (intent === "courses") {
        await goto("/global");
      } else if (intent === "agent") {
        await goto("/settings?tab=ai&section=connect");
      } else {
        await goto("/?autofocus=1");
      }
    } finally {
      finishing = false;
    }
  }

  async function skip() {
    if (finishing) return;
    finishing = true;
    try {
      await completeOnboarding();
    } finally {
      finishing = false;
    }
  }

  function shortFolder(path: string): string {
    if (!path) return "";
    const parts = path.split(/[\\/]/).filter(Boolean);
    return parts.length > 2 ? `…/${parts.slice(-2).join("/")}` : path;
  }

  let finishLabel = $derived(
    intent === "courses"
      ? ($t("onboarding.v2.cta_courses") as string)
      : intent === "agent"
        ? ($t("onboarding.v2.cta_agent") as string)
        : ($t("onboarding.v2.cta_downloads") as string),
  );
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog
  bind:this={dialogEl}
  class="onboarding-dialog"
  aria-labelledby="onboarding-heading"
  oncancel={(e) => {
    e.preventDefault();
    void skip();
  }}
  onkeydown={handleKeydown}
>
  <div class="wizard">
    <header class="wizard-header">
      <div
        class="wizard-progress"
        dir="ltr"
        role="progressbar"
        aria-valuenow={progress}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-label={stepLabel}
      >
        <div class="wizard-progress-fill" style:width="{progress}%"></div>
      </div>

      <span class="step-indicator" role="status" aria-atomic="true">
        {stepLabel}
      </span>

      <div class="header-right">
        <label class="lang-pill" aria-label={$t("onboarding.language_label") as string}>
          <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="8" cy="8" r="6" />
            <path d="M2 8h12M8 2a9 9 0 0 1 0 12M8 2a9 9 0 0 0 0 12" />
          </svg>
          <select
            class="lang-select"
            value={settings?.appearance.language ?? "en"}
            onchange={changeLanguage}
            aria-label={$t("onboarding.language_label") as string}
          >
            {#each LANGUAGES as [code, name] (code)}
              <option value={code}>{name}</option>
            {/each}
          </select>
        </label>

        <button type="button" class="skip-btn" onclick={skip} disabled={finishing}>
          {$t("onboarding.skip")}
        </button>
      </div>
    </header>

    <div class="wizard-body">
      {#if step === 1}
        <div class="step">
          <LoopMascot variant="idle" size={76} />
          <h2 id="onboarding-heading" tabindex="-1">{$t("onboarding.v2.step1_title")}</h2>
          <p class="step-desc">{$t("onboarding.v2.step1_desc", { key: shortcut("K") })}</p>

          <div class="intent-list" role="radiogroup" aria-label={$t("onboarding.v2.step1_title") as string}>
            <button
              type="button"
              class="intent-card"
              class:active={intent === "downloads"}
              role="radio"
              aria-checked={intent === "downloads"}
              tabindex={intent === "downloads" ? 0 : -1}
              onkeydown={(e) => radioKeydown(e, INTENTS, "downloads", (v) => (intent = v))}
              onclick={() => (intent = "downloads")}
            >
              <span class="intent-icon" aria-hidden="true">
                <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M10 3v10M6 9.5 10 13.5l4-4M4 16.5h12" />
                </svg>
              </span>
              <span class="intent-copy">
                <span class="intent-head">
                  <span class="intent-label">{$t("onboarding.v2.goal_downloads_title")}</span>
                  <span class="badge-default">{$t("onboarding.v2.most_common")}</span>
                </span>
                <span class="intent-desc">{$t("onboarding.v2.goal_downloads_desc")}</span>
              </span>
              <kbd class="intent-key" aria-hidden="true">1</kbd>
            </button>

            <button
              type="button"
              class="intent-card"
              class:active={intent === "courses"}
              role="radio"
              aria-checked={intent === "courses"}
              tabindex={intent === "courses" ? 0 : -1}
              onkeydown={(e) => radioKeydown(e, INTENTS, "courses", (v) => (intent = v))}
              onclick={() => (intent = "courses")}
            >
              <span class="intent-icon" aria-hidden="true">
                <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M2.5 7 10 3.5 17.5 7 10 10.5 2.5 7z" />
                  <path d="M5.5 8.5v5c0 1.4 2 2.5 4.5 2.5s4.5-1.1 4.5-2.5v-5" />
                </svg>
              </span>
              <span class="intent-copy">
                <span class="intent-head">
                  <span class="intent-label">{$t("onboarding.v2.goal_courses_title")}</span>
                </span>
                <span class="intent-desc">{$t("onboarding.v2.goal_courses_desc")}</span>
              </span>
              <kbd class="intent-key" aria-hidden="true">2</kbd>
            </button>

            <button
              type="button"
              class="intent-card"
              class:active={intent === "agent"}
              role="radio"
              aria-checked={intent === "agent"}
              tabindex={intent === "agent" ? 0 : -1}
              onkeydown={(e) => radioKeydown(e, INTENTS, "agent", (v) => (intent = v))}
              onclick={() => (intent = "agent")}
            >
              <span class="intent-icon" aria-hidden="true">
                <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
                  <rect x="3" y="4" width="14" height="12" rx="2.5" />
                  <path d="m7 9 2 1.8L7 12.5M11 12.5h3" />
                </svg>
              </span>
              <span class="intent-copy">
                <span class="intent-head">
                  <span class="intent-label">{$t("onboarding.v2.goal_agent_title")}</span>
                </span>
                <span class="intent-desc">{$t("onboarding.v2.goal_agent_desc")}</span>
              </span>
              <kbd class="intent-key" aria-hidden="true">3</kbd>
            </button>
          </div>

          <div class="theme-strip">
            <div class="theme-swatches" role="radiogroup" aria-label={$t("onboarding.theme_label") as string}>
              {#each DESIGNS as item (item.id)}
                <button
                  type="button"
                  class="swatch-pill"
                  class:active={activeDesign === item.id}
                  role="radio"
                  aria-checked={activeDesign === item.id}
                  tabindex={activeDesign === item.id ? 0 : -1}
                  onkeydown={(e) => radioKeydown(e, DESIGN_IDS, item.id, pickDesign)}
                  onclick={() => pickDesign(item.id)}
                >
                  <span
                    class="swatch-dot"
                    data-design={item.id}
                    data-theme={previewMode}
                    aria-hidden="true"
                  >
                    <span class="swatch-dot-accent"></span>
                  </span>
                  <span>{$t(item.nameKey)}</span>
                </button>
              {/each}
            </div>

            <div class="mode-toggle" role="radiogroup" aria-label={$t("onboarding.v2.mode_label") as string}>
              {#each MODES as [m, key] (m)}
                <button
                  type="button"
                  class="mode-btn"
                  class:active={activeMode === m}
                  role="radio"
                  aria-checked={activeMode === m}
                  tabindex={activeMode === m ? 0 : -1}
                  onkeydown={(e) => radioKeydown(e, MODE_IDS, m, pickMode)}
                  onclick={() => pickMode(m)}
                >
                  {$t(key)}
                </button>
              {/each}
            </div>
          </div>
        </div>
      {:else}
        <div class="step step-readiness">
          <h2 id="onboarding-heading" tabindex="-1">
            {intent === "courses"
              ? $t("onboarding.v2.step2_courses_title")
              : intent === "agent"
                ? $t("onboarding.v2.step2_agent_title")
                : $t("onboarding.v2.step2_downloads_title")}
          </h2>
          <p class="step-desc">
            {intent === "courses"
              ? $t("onboarding.v2.step2_courses_desc")
              : intent === "agent"
                ? $t("onboarding.v2.step2_agent_desc")
                : $t("onboarding.v2.step2_downloads_desc")}
          </p>

          {#if intent === "downloads"}
            <div class="ready-cards">
              <div class="ready-card">
                <div class="ready-card-copy">
                  <strong>{$t("onboarding.v2.ext_card_title")}</strong>
                  <p>{$t("onboarding.v2.ext_card_desc")}</p>
                </div>
                {#if extPaired && extExportedPath}
                  <div class="ready-inline-actions">
                    <span class="status-pill status-pill--ok">
                      <span class="status-dot" aria-hidden="true"></span>
                      {$t("onboarding.v2.ext_ready")}
                    </span>
                    <button type="button" class="btn btn-ghost btn-sm extension-folder" onclick={openExtensionFolder}>
                      {$t("settings.browser_ext.open_folder")}
                    </button>
                  </div>
                {:else}
                  <button
                    type="button"
                    class="btn btn-secondary btn-sm"
                    aria-disabled={extBusy || undefined}
                    onclick={(e) => setupAction(e.currentTarget, installAndPairExtension, ".extension-folder")}
                  >
                    {extBusy ? $t("settings.browser_ext.extracting") : $t("onboarding.v2.ext_cta")}
                  </button>
                {/if}
              </div>

              <div class="ready-card">
                <div class="ready-row">
                  <div class="ready-card-copy">
                    <strong>{$t("onboarding.folder_current")}</strong>
                    <span class="mono-path" dir="ltr" title={outputDir}>{shortFolder(outputDir)}</span>
                  </div>
                  <button type="button" class="btn btn-ghost btn-sm" onclick={chooseFolder}>
                    {$t("onboarding.folder_change")}
                  </button>
                </div>

                <div class="engine-bar" role="status" tabindex="-1">
                  {#if engineState === "ready"}
                    <span class="status-pill status-pill--ok">
                      <span class="status-dot" aria-hidden="true"></span>
                      {$t("onboarding.v2.engine_ready")}
                    </span>
                  {:else if engineState === "error"}
                    <span class="status-pill status-pill--warn">{$t("onboarding.v2.engine_failed")}</span>
                    <button type="button" class="btn btn-ghost btn-sm" onclick={(e) => {
                      e.currentTarget.closest<HTMLElement>(".engine-bar")?.focus();
                      void preflightEngine();
                    }}>
                      {$t("settings.rebrand.state.retry")}
                    </button>
                  {:else}
                    <span class="status-pill">
                      <span class="spinner mini-spinner" aria-hidden="true"></span>
                      {$t("onboarding.v2.engine_installing")}
                    </span>
                  {/if}
                </div>
                {#if engineError}
                  <p class="tiny-error" role="alert">{engineError}</p>
                {/if}
              </div>
            </div>
          {:else if intent === "courses"}
            <div class="ready-cards">
              <div class="ready-card">
                <div class="ready-card-copy">
                  <strong>{$t("onboarding.v2.courses_session_title")}</strong>
                  <p>{$t("onboarding.v2.courses_session_desc")}</p>
                </div>
                {#if boundBrowser}
                  <span class="status-pill status-pill--ok browser-status" role="status" tabindex="-1">
                    <span class="status-dot" aria-hidden="true"></span>
                    {$t("onboarding.v2.browser_bound", { name: boundBrowser })}
                  </span>
                {:else if browserSources.length > 0}
                  <div class="browser-list">
                    {#each browserSources.slice(0, 3) as source (source.id)}
                      <button
                        type="button"
                        class="btn btn-secondary btn-sm"
                        disabled={bindingBrowser !== null && bindingBrowser !== source.id}
                        aria-disabled={bindingBrowser === source.id || undefined}
                        onclick={(e) => setupAction(e.currentTarget, () => bindBrowserSession(source), ".browser-status")}
                      >
                        {#if bindingBrowser === source.id}<span class="spinner mini-spinner" aria-hidden="true"></span>{/if}
                        {$t("onboarding.v2.use_browser", { name: source.name })}
                      </button>
                    {/each}
                  </div>
                {/if}
                <div class="ready-inline-actions">
                  {#if extPaired && extExportedPath}
                    <button type="button" class="btn btn-ghost btn-sm extension-folder" onclick={openExtensionFolder}>
                      {$t("settings.browser_ext.open_folder")}
                    </button>
                  {:else}
                    <button type="button" class="btn btn-ghost btn-sm" aria-disabled={extBusy || undefined}
                      onclick={(e) => setupAction(e.currentTarget, installAndPairExtension, ".extension-folder")}>
                      {$t("onboarding.v2.ext_cta")}
                    </button>
                  {/if}
                </div>
              </div>

              <div class="ready-card">
                <div class="ready-card-copy">
                  <strong>{$t("onboarding.v2.courses_helpers_title")}</strong>
                </div>
                <div class="helper-pills">
                  {#each CORE_COURSE_HELPERS as hid (hid)}
                    {@const st = helperState[hid]}
                    <span class="helper-pill" class:ready={st === "ready"}>
                      <PlatformLogo id={hid} name="" size={18} rounded="sm" />
                      <span>{hid === "udemy" ? "Udemy" : "Hotmart"}</span>
                      {#if st === "ready"}
                        <span class="status-dot" aria-hidden="true"></span>
                      {:else if st === "installing" || st === "checking"}
                        <span class="spinner mini-spinner" aria-hidden="true"></span>
                      {/if}
                    </span>
                  {/each}
                </div>
                <div class="ready-row">
                  <span class="mono-path" dir="ltr" title={outputDir}>{shortFolder(outputDir)}</span>
                  <button type="button" class="btn btn-ghost btn-sm" onclick={chooseFolder}>
                    {$t("onboarding.folder_change")}
                  </button>
                </div>
              </div>
            </div>
          {:else}
            <div class="ready-cards">
              <div class="ready-card">
                <div class="ready-card-copy">
                  <strong>{$t("onboarding.v2.mcp_agents_title")}</strong>
                  {#if installedTools.length === 0}
                    <p>{$t("onboarding.v2.mcp_agents_empty")}</p>
                  {/if}
                </div>
                {#if installedTools.length > 0}
                  <ul class="agent-list">
                    {#each installedTools.slice(0, 4) as tool (tool.id)}
                      {@const connecting = connectingTool === tool.id}
                      <li>
                        <span class="agent-name">{tool.name}</span>
                        {#if tool.connected}
                          <span class="status-pill status-pill--ok" role="status" tabindex="-1"
                            aria-label={`${tool.name} ${$t("onboarding.v2.mcp_connected")}`}>
                            <span class="status-dot" aria-hidden="true"></span>
                            {$t("onboarding.v2.mcp_connected")}
                          </span>
                        {:else}
                          <button
                            type="button"
                            class="btn btn-secondary btn-sm"
                            aria-label={`${$t(connecting ? "connect.connecting" : "onboarding.v2.mcp_connect")} ${tool.name}`}
                            disabled={connectingTool !== null && !connecting}
                            aria-disabled={connecting || undefined}
                            onclick={(e) => setupAction(e.currentTarget, () => connectCodingTool(tool), ".status-pill")}
                          >
                            {#if connecting}<span class="spinner mini-spinner" aria-hidden="true"></span>{/if}
                            {$t("onboarding.v2.mcp_connect")}
                          </button>
                        {/if}
                      </li>
                    {/each}
                  </ul>
                {/if}
              </div>

              <div class="ready-card safety-card">
                <div class="safety-row">
                  <LoopMascot variant="mark" size={28} />
                  <p class="safety-copy">{$t("onboarding.v2.mcp_safety_note")}</p>
                </div>
                <button type="button" class="btn btn-ghost btn-sm" onclick={copyTestPrompt}>
                  {copiedPrompt ? $t("agents.mcp.copied") : $t("onboarding.v2.mcp_copy_prompt")}
                </button>
              </div>
            </div>
          {/if}
        </div>
      {/if}
    </div>

    <footer class="wizard-footer">
      {#if step === 2}
        <button type="button" class="btn btn-ghost" onclick={() => showStep(1)} disabled={finishing}>
          {$t("onboarding.back")}
        </button>
      {:else}
        <span></span>
      {/if}

      {#if step === 1}
        <button type="button" class="btn btn-primary btn-lg" onclick={() => showStep(2)}>
          {$t("onboarding.next")}
        </button>
      {:else}
        <button type="button" class="btn btn-primary btn-lg" onclick={finish} disabled={finishing}>
          {finishLabel}
        </button>
      {/if}
    </footer>
  </div>
  <Toast modal />
</dialog>

<style>
  .onboarding-dialog {
    margin: auto;
    border: var(--hairline, 1px) solid var(--border, var(--content-border));
    border-radius: var(--pane-radius, var(--radius-xl));
    background: var(--popup-bg, var(--pane-bg));
    color: var(--text);
    padding: 0;
    width: 92%;
    max-width: 540px;
    max-height: 90vh;
    max-height: 90dvh;
    animation: dialog-in var(--duration-base, 200ms) var(--ease-out);
    box-shadow: var(--elev-3);
    overflow: hidden;
  }

  .onboarding-dialog::backdrop {
    background: var(--dialog-backdrop, rgba(0, 0, 0, 0.48));
    animation: backdrop-in var(--duration-fast, 120ms) var(--ease-out);
  }

  @keyframes dialog-in {
    from {
      opacity: 0;
      transform: scale(0.97) translateY(6px);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }

  @keyframes backdrop-in {
    from { opacity: 0; }
    to { opacity: 1; }
  }

  .wizard {
    display: flex;
    flex-direction: column;
    max-height: 90vh;
    max-height: 90dvh;
  }

  .wizard-header {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding-block: var(--space-4) 0;
    padding-inline: var(--space-5);
    flex-shrink: 0;
  }

  .wizard-progress {
    position: absolute;
    inset-block-start: 0;
    inset-inline: 0;
    height: 3px;
    background: var(--fill-1);
  }

  .wizard-progress-fill {
    height: 100%;
    background: var(--accent);
    transition: width var(--duration-base, 200ms) var(--ease-out);
  }

  .step-indicator {
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
  }

  .header-right {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }

  .lang-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding-inline: 8px 4px;
    height: 28px;
    border-radius: var(--radius-full);
    background: var(--surface);
    border: var(--hairline, 1px) solid var(--content-border);
    color: var(--text-muted);
  }

  .lang-pill:focus-within {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .lang-select {
    border: none;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: var(--text-xs);
    cursor: pointer;
    padding-inline-end: 2px;
    outline: none;
  }

  .lang-select:focus-visible {
    outline: none;
  }

  .skip-btn {
    font: inherit;
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--text-dim);
    background: none;
    border: none;
    cursor: pointer;
    padding: 4px 8px;
    border-radius: var(--radius-sm);
  }

  @media (hover: hover) {
    .skip-btn:hover {
      color: var(--text);
      background: var(--fill-1);
    }
  }

  .skip-btn:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .wizard-body {
    flex: 1;
    display: flex;
    justify-content: center;
    padding: var(--space-4) var(--space-5);
    overflow-y: auto;
    min-height: 0;
  }

  .step {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: var(--space-2);
    width: 100%;
  }

  .step h2 {
    margin: var(--space-1) 0 0;
    font-family: var(--font-display);
    font-size: var(--text-xl);
    line-height: 1.2;
    font-weight: var(--display-weight, 700);
    letter-spacing: var(--display-tracking, -0.02em);
    color: var(--text);
    text-wrap: balance;
  }

  .step-desc {
    font-size: var(--text-sm);
    color: var(--text-muted);
    line-height: 1.45;
    max-width: 46ch;
    margin: 0;
    text-wrap: balance;
  }

  .intent-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    width: 100%;
    margin-block-start: var(--space-2);
  }

  .intent-card {
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
    width: 100%;
    padding: var(--space-3);
    text-align: start;
    background: var(--surface);
    border: var(--hairline, 1px) solid var(--content-border);
    border-radius: var(--radius-lg);
    color: var(--text);
    font: inherit;
    cursor: pointer;
    transition: background var(--duration-fast) var(--ease-out), border-color var(--duration-fast) var(--ease-out);
  }

  @media (hover: hover) {
    .intent-card:hover {
      background: var(--surface-hi, var(--fill-1));
    }
  }

  .intent-card.active {
    border-color: var(--accent);
    box-shadow: inset 0 0 0 1px var(--accent);
    background: color-mix(in srgb, var(--accent-soft) 55%, var(--surface));
  }

  .intent-card:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .intent-icon {
    width: 34px;
    height: 34px;
    border-radius: var(--radius-md);
    background: var(--surface-sunken, var(--fill-1));
    color: var(--text-muted);
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }

  .intent-card.active .intent-icon {
    background: var(--accent-soft);
    color: var(--accent-text, var(--accent));
  }

  .intent-copy {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .intent-head {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .intent-label {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text);
  }

  .badge-default {
    font-size: var(--text-caption);
    font-weight: 600;
    padding: 1px 7px;
    border-radius: var(--radius-full);
    background: var(--accent-soft);
    color: var(--accent-text, var(--accent));
  }

  .intent-desc {
    font-size: var(--text-xs);
    color: var(--text-muted);
    line-height: 1.4;
  }

  .intent-key {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-dim);
    background: var(--surface-sunken, var(--fill-1));
    border: var(--hairline, 1px) solid var(--content-border);
    border-radius: var(--radius-xs);
    padding: 1px 6px;
    flex-shrink: 0;
    align-self: center;
  }

  .theme-strip {
    width: 100%;
    margin-block-start: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-lg);
    background: var(--surface);
    border: var(--hairline, 1px) solid var(--content-border);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .theme-swatches {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 6px;
  }

  .swatch-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding-inline: 8px 10px;
    border-radius: var(--radius-full);
    border: var(--hairline, 1px) solid var(--content-border);
    background: var(--pane-bg, var(--bg));
    color: var(--text-muted);
    font: inherit;
    font-size: var(--text-xs);
    font-weight: 500;
    cursor: pointer;
    transition: border-color var(--duration-fast) var(--ease-out), color var(--duration-fast) var(--ease-out);
  }

  @media (hover: hover) {
    .swatch-pill:hover {
      color: var(--text);
      border-color: var(--border-strong, var(--accent));
    }
  }

  .swatch-pill.active {
    border-color: var(--accent);
    box-shadow: inset 0 0 0 1px var(--accent);
    color: var(--text);
    font-weight: 600;
  }

  .swatch-pill:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .swatch-dot {
    width: 14px;
    height: 14px;
    border-radius: var(--radius-full);
    background: var(--pane-bg);
    border: 1px solid var(--border-strong, var(--border));
    display: grid;
    place-items: center;
    flex-shrink: 0;
  }

  .swatch-dot-accent {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-full);
    background: var(--accent);
  }

  .mode-toggle {
    display: inline-flex;
    align-self: center;
    padding: 2px;
    border-radius: var(--radius-full);
    background: var(--surface-sunken, var(--fill-1));
    gap: 2px;
  }

  .mode-btn {
    border: none;
    background: transparent;
    color: var(--text-muted);
    font: inherit;
    font-size: var(--text-xs);
    font-weight: 500;
    padding: 3px 10px;
    border-radius: var(--radius-full);
    cursor: pointer;
  }

  .mode-btn.active {
    background: var(--pane-bg, var(--surface-hi));
    color: var(--text);
    font-weight: 600;
  }

  .mode-btn:focus-visible {
    outline: var(--focus-ring);
    outline-offset: 1px;
  }

  .ready-cards {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    width: 100%;
    margin-block-start: var(--space-2);
    text-align: start;
  }

  .ready-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--surface);
    border: var(--hairline, 1px) solid var(--content-border);
  }

  .ready-card-copy {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .ready-card-copy strong {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text);
  }

  .ready-card-copy p {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--text-muted);
    line-height: 1.45;
  }

  .ready-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .ready-inline-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .browser-list {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .mono-path {
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .engine-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding-block-start: var(--space-1);
    border-block-start: var(--hairline, 1px) solid var(--content-border);
  }

  .status-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-muted);
  }

  .status-pill--ok {
    color: var(--success);
  }

  .status-pill--warn {
    color: var(--warning);
  }

  .status-dot {
    width: 7px;
    height: 7px;
    border-radius: var(--radius-full);
    background: var(--success);
    flex-shrink: 0;
  }

  .mini-spinner {
    width: 12px;
    height: 12px;
  }

  .tiny-error {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--error);
    overflow-wrap: anywhere;
  }

  .helper-pills {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .helper-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px 4px 6px;
    border-radius: var(--radius-full);
    background: var(--pane-bg, var(--bg));
    border: var(--hairline, 1px) solid var(--content-border);
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text);
  }

  .helper-pill.ready {
    border-color: color-mix(in srgb, var(--success) 38%, transparent);
  }

  .agent-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .agent-list li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding-block: 4px;
    border-block-start: var(--hairline, 1px) solid var(--content-border);
  }

  .agent-list li:first-child {
    border-block-start: none;
  }

  .agent-name {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text);
  }

  .safety-card {
    flex-direction: row;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
  }

  .safety-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex: 1 1 240px;
  }

  .safety-copy {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--text-muted);
    line-height: 1.45;
  }

  .wizard-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5) var(--space-4);
    border-block-start: var(--hairline, 1px) solid var(--content-border);
    flex-shrink: 0;
  }

  @media (prefers-reduced-motion: reduce) {
    .onboarding-dialog,
    .onboarding-dialog::backdrop {
      animation: none;
    }

    .wizard-progress-fill,
    .intent-card,
    .swatch-pill {
      transition: none;
    }
  }
</style>
