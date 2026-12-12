<script lang="ts">
  import { page } from "$app/state";
  import { goto } from "$app/navigation";
  import { tick } from "svelte";
  import { t } from "$lib/i18n";
  import {
    getSettings,
    getSettingsLoadState,
    getPendingEffects,
    loadSettings,
    retrySettingsEffect,
    type SettingsSection,
  } from "$lib/stores/settings-store.svelte";
  import type { ResetScope } from "$lib/stores/settings-v3-types";
  import { getUpdateInfo, installAvailableUpdate } from "$lib/stores/update-store.svelte";
  import { DOWNLOAD_PAGE } from "$lib/updater";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import { searchSettings, settingsEntryUrl, type SettingSearchEntry } from "$lib/settings-search";
  import { CATEGORY_LABEL_KEYS, focusWhenReady, resolveSettingsLocation, type SettingsCategory } from "$lib/settings-navigation";
  import SettingsShell from "#components/settings/rebrand/SettingsShell.svelte";
  import SettingsNav from "#components/settings/rebrand/SettingsNav.svelte";
  import SettingsSearchResults from "#components/settings/rebrand/SettingsSearchResults.svelte";
  import SettingsEmptyState from "#components/settings/rebrand/SettingsEmptyState.svelte";
  import SettingsIcon from "#components/settings/rebrand/SettingsIcon.svelte";
  import SettingsResetDialog from "#components/settings/rebrand/SettingsResetDialog.svelte";
  import AppearanceCategory from "#components/settings/categories/AppearanceCategory.svelte";
  import DownloadsCategory from "#components/settings/categories/DownloadsCategory.svelte";
  import AiCategory from "#components/settings/categories/AiCategory.svelte";
  import IntegrationsCategory from "#components/settings/categories/IntegrationsCategory.svelte";
  import AdvancedCategory from "#components/settings/categories/AdvancedCategory.svelte";
  import SettingsGeneral from "#components/settings/rebrand/SettingsGeneral.svelte";

  let settings = $derived(getSettings());
  let loadState = $derived(getSettingsLoadState());
  let pendingEffects = $derived(getPendingEffects().filter((effect) => effect.retryable));
  let updateInfo = $derived(getUpdateInfo());
  let updating = $derived(!!updateInfo.updating);
  let updateProgress = $derived(updateInfo.progress ?? null);
  let updateError = $state<string | null>(null);

  let location = $derived(resolveSettingsLocation(new URL(page.url.href)));
  let activeCategory = $derived<SettingsCategory>(location.tab);

  $effect(() => {
    const { changed, canonicalHref } = location;
    if (!changed) return;
    void goto(canonicalHref, { replace: true, reset: false });
  });

  let searchQuery = $state("");
  let lastSearch = $state("");
  let searchInput = $state<HTMLInputElement | null>(null);
  let isSearching = $derived(searchQuery.trim().length > 0);
  let results = $derived(searchSettings(searchQuery, (key) => $t(key)));
  let cameFromSearch = $state(false);

  async function openResult(entry: SettingSearchEntry) {
    lastSearch = searchQuery;
    cameFromSearch = true;
    focusedHref = "";
    searchQuery = "";
    await goto(settingsEntryUrl(entry), { reset: false });
  }

  function backToSearch() {
    searchQuery = lastSearch;
    cameFromSearch = false;
    void tick().then(() => searchInput?.focus());
  }

  function isEditable(node: Element | null): boolean {
    if (!node || node === searchInput) return false;
    const el = node as HTMLElement;
    return el.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName);
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key.toLowerCase() !== "f" || !(e.metaKey || e.ctrlKey) || e.altKey || e.shiftKey) return;
    if (isEditable(document.activeElement)) return;
    if (document.querySelector("dialog[open]")) return;
    e.preventDefault();
    searchInput?.focus();
    searchInput?.select();
  }

  let ready = $derived(settings !== null);
  let focusedHref = "";
  $effect(() => {
    const { setting, section, canonicalHref } = location;
    if (isSearching || location.changed || !ready) return;
    if (!setting && !section) return;
    if (focusedHref === canonicalHref) return;
    focusedHref = canonicalHref;
    let cleanup = () => {};
    let cancelled = false;
    const focusSection = () => {
      if (cancelled) return;
      cleanup = section
        ? focusWhenReady(`#settings-group-${CSS.escape(section)}`, { timeoutMs: 3000 })
        : focusWhenReady("#settings-panel-title", { timeoutMs: 1000 });
    };
    void tick().then(() => {
      if (cancelled) return;
      if (setting) {
        cleanup = focusWhenReady(`#settings-active-panel [data-setting-key="${CSS.escape(setting)}"]`, {
          timeoutMs: 1500,
          preferControl: true,
          onUnavailable: focusSection,
        });
      } else {
        focusSection();
      }
    });
    return () => { cancelled = true; cleanup(); };
  });

  let resetOpen = $state(false);
  let resetScope = $state<ResetScope>({ kind: "app" });
  function askReset(scope: ResetScope) {
    resetScope = scope;
    resetOpen = true;
  }
  let resetSectionName = $derived(resetScope.kind === "section" ? $t(CATEGORY_LABEL_KEYS[resetScope.section as SettingsCategory]) : "");

  async function openDownloadPage() {
    const url = updateInfo.downloadUrl ?? DOWNLOAD_PAGE;
    try {
      const shell = await import("@tauri-apps/plugin-shell");
      await shell.open(url);
    } catch {
      window.open(url, "_blank", "noopener,noreferrer");
    }
  }

  async function handleUpdate() {
    if (updating) return;
    if (updateInfo.selfUpdate === false) {
      await openDownloadPage();
      return;
    }
    updateError = null;
    try {
      await installAvailableUpdate();
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e || $t("common.error"));
      updateError = $t("settings.update_failed", { error: msg }) as string;
      showToast("error", updateError);
    }
  }

  let retryingEffects = $state(false);
  async function retryEffects() {
    if (retryingEffects) return;
    retryingEffects = true;
    try { for (const effect of pendingEffects) await retrySettingsEffect(effect.id); }
    catch { }
    finally { retryingEffects = false; }
  }

  const RECOVERED_KEY = "settings.rebrand.state.recovered";
  let recoveredFields = $derived(loadState.kind === "ready" && loadState.loadStatus.kind === "recovered" ? loadState.loadStatus.fields : []);
  let recoveredText = $derived($t(RECOVERED_KEY));

  const SECTION_OF: Record<SettingsCategory, SettingsSection> = {
    general: "general", appearance: "appearance", downloads: "downloads",
    ai: "ai", integrations: "integrations", advanced: "advanced",
  };

</script>

<svelte:window onkeydown={onKeydown} />

{#snippet sectionReset(category: SettingsCategory)}
  <div class="section-reset">
    <button type="button" class="btn btn-secondary btn-sm" onclick={() => askReset({ kind: "section", section: SECTION_OF[category] })}>
      {$t("settings.rebrand.reset.section_action")}
    </button>
  </div>
{/snippet}

{#snippet nav()}
  <div class="settings-search-field">
    <span class="search-icon"><SettingsIcon name="search" size={18} /></span>
    <input
      bind:this={searchInput}
      bind:value={searchQuery}
      type="search"
      class="settings-search-input"
      aria-label={$t("settings.rebrand.search.label")}
      aria-describedby="settings-search-hint"
      spellcheck="false"
      autocomplete="off"
    />
    <span id="settings-search-hint" class="search-hint" aria-hidden="true" hidden={searchQuery !== ""}>{$t("settings.rebrand.search.placeholder")}</span>
    {#if isSearching}
      <button type="button" class="clear-search" aria-label={$t("settings.rebrand.search.clear")} onclick={() => { searchQuery = ""; searchInput?.focus(); }}>×</button>
    {/if}
  </div>
  <SettingsNav active={activeCategory} searching={isSearching} onNavigate={() => { searchQuery = ""; lastSearch = ""; cameFromSearch = false; }} />
{/snippet}

{#snippet banner()}
  {#if updateInfo.available || updateInfo.signatureBlocked}
    <div class="settings-banner update-banner" class:blocked={updateInfo.signatureBlocked}>
      {#if updateInfo.signatureBlocked}<SettingsIcon name="alert" size={20} />{/if}
      <div class="update-banner-copy">
        {#if updateInfo.signatureBlocked}
          <div role="alert">
            <strong>{$t("settings.update_blocked")}</strong>
            <p>{$t("settings.update_signature_failed")}</p>
          </div>
        {:else}
          <span>
            {#if updating && updateProgress === 100}
              {$t("settings.update_verifying")}
            {:else if updating}
              {updateProgress !== null
                ? $t("settings.update_downloading_pct", { percent: String(updateProgress) })
                : $t("settings.update_downloading")}
            {:else}
              {@const [before, after] = $t("settings.update_available", { version: "{version}" }).split("{version}")}
              {before}<bdi dir="ltr">{updateInfo.version}</bdi>{after}
            {/if}
          </span>
          {#if updateInfo.selfUpdate === false}
            <span class="update-banner-note">{$t("settings.update_manual_hint")}</span>
          {:else if updateError}
            <span class="update-banner-error" role="alert">{updateError}</span>
          {/if}
        {/if}
      </div>
      <button type="button" class="btn btn-secondary btn-sm" onclick={handleUpdate} disabled={updating}>
        {updateInfo.selfUpdate === false ? $t("settings.update_open_download") : $t("settings.update_button")}
      </button>
    </div>
  {/if}
  {#if recoveredFields.length > 0 && recoveredText !== RECOVERED_KEY}
    <div class="settings-banner" role="status">
      <SettingsIcon name="alert" size={18} />
      <span>{recoveredText} <bdi dir="ltr">{recoveredFields.join(", ")}</bdi></span>
    </div>
  {/if}
  {#if pendingEffects.length > 0}
    <div class="settings-banner" role="status">
      <span>{$t("settings.rebrand.state.pending_apply")}</span>
      <button type="button" class="btn btn-secondary btn-sm" onclick={retryEffects} disabled={retryingEffects}>{$t("settings.rebrand.state.retry_apply")}</button>
    </div>
  {/if}
{/snippet}

<SettingsShell {nav} {banner} busy={loadState.kind === "loading"}>
  {#if isSearching}
    <SettingsSearchResults {results} onOpen={openResult} onClear={() => { searchQuery = ""; searchInput?.focus(); }} />
  {:else}
    <section id="settings-active-panel" class="settings-panel-rebrand" aria-labelledby="settings-panel-title">
      <h1 id="settings-panel-title" class="settings-title" tabindex="-1">{$t(CATEGORY_LABEL_KEYS[activeCategory])}</h1>

      {#if cameFromSearch && lastSearch && location.setting}
        <div class="search-destination">
          <p>{$t("settings.search.destination_hint")}</p>
          <button type="button" class="btn btn-secondary btn-sm" onclick={backToSearch}>{$t("settings.search.back")}</button>
        </div>
      {/if}

      {#if loadState.kind === "failed"}
        <SettingsEmptyState error title={$t("settings.rebrand.state.unavailable")} onRetry={() => { void loadSettings().catch(() => {}); }} />
      {:else if !settings}
        <div class="settings-skeleton" role="status" aria-busy="true">
          {#each [0, 1, 2, 3] as row (row)}<span class="skeleton-row" aria-hidden="true"></span>{/each}
          <span class="visually-hidden">{$t("settings.rebrand.state.loading")}</span>
        </div>
      {:else if activeCategory === "general"}
        <SettingsGeneral />
        {@render sectionReset("general")}
      {:else if activeCategory === "appearance"}
        <AppearanceCategory />
        {@render sectionReset("appearance")}
      {:else if activeCategory === "downloads"}
        <DownloadsCategory />
        {@render sectionReset("downloads")}
      {:else if activeCategory === "ai"}
        <AiCategory />
      {:else if activeCategory === "integrations"}
        <IntegrationsCategory />
      {:else if activeCategory === "advanced"}
        <AdvancedCategory {askReset} />
      {/if}
    </section>
  {/if}
</SettingsShell>

<SettingsResetDialog bind:open={resetOpen} scope={resetScope} sectionName={resetSectionName} />

<style>
  .settings-search-field { position: relative; display: grid; grid-template-columns: minmax(0, 1fr); }
  .search-icon { position: absolute; z-index: 1; inset-block-start: 7px; inset-inline-start: 8px; color: var(--text-muted); pointer-events: none; display: inline-flex; }
  .settings-search-input, .search-hint { grid-area: 1 / 1; }
  .search-hint {
    box-sizing: border-box;
    padding-block: 7px;
    padding-inline: 33px 9px;
    font-size: 13px;
    line-height: 18px;
    color: var(--text-muted);
    overflow-wrap: anywhere;
    pointer-events: none;
  }
  .search-hint[hidden] { display: none; }
  .settings-search-input {
    inline-size: 100%;
    block-size: 100%;
    min-block-size: 32px;
    box-sizing: border-box;
    padding-block: 0;
    padding-inline: 32px 28px;
    border: 1px solid var(--separator);
    border-radius: 6px;
    background: var(--control-bg, var(--surface));
    color: var(--text);
    font: inherit;
    font-size: 13px;
  }
  .settings-search-input:focus-visible { outline: var(--focus-ring); outline-offset: var(--focus-ring-offset, 2px); }
  .settings-search-input::-webkit-search-cancel-button { display: none; }
  .clear-search {
    position: absolute;
    inset-block-start: 4px;
    inset-inline-end: 4px;
    inline-size: 24px;
    block-size: 24px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }
  .clear-search:focus-visible { outline: var(--focus-ring); outline-offset: var(--focus-ring-offset, 2px); }
  .settings-panel-rebrand { min-inline-size: 0; }
  .settings-banner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2) var(--space-3);
    margin-block-end: var(--space-4);
    padding: var(--space-3);
    border: 1px solid var(--separator);
    border-radius: 10px;
    background: var(--accent-soft);
    font-size: 13px;
    line-height: 20px;
    color: var(--text);
  }
  .update-banner-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1 1 16rem;
    min-inline-size: 0;
    overflow-wrap: anywhere;
  }
  .update-banner.blocked {
    background: color-mix(in srgb, var(--warning) 10%, var(--pane-bg));
    border-color: color-mix(in srgb, var(--warning) 38%, var(--separator));
  }
  .update-banner-copy p { margin: 2px 0 0; }
  .update-banner .btn {
    white-space: normal;
    height: auto;
    min-height: 32px;
    max-inline-size: 100%;
    padding-block: var(--space-1);
    line-height: 1.35;
  }
  .update-banner-note {
    font-size: 12px;
    line-height: 17px;
    color: var(--text-muted);
  }
  .update-banner-error {
    font-size: 12px;
    line-height: 17px;
    color: var(--danger);
  }
  .search-destination {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-3);
    margin-block-end: var(--space-4);
    padding: var(--space-3);
    border-inline-start: 2px solid var(--accent);
    background: var(--accent-soft);
  }
  .search-destination p { margin: 0; flex: 1 1 16rem; font-size: 12px; line-height: 18px; color: var(--text-muted); }
  .settings-skeleton { display: flex; flex-direction: column; gap: var(--space-3); }
  .skeleton-row { display: block; block-size: 40px; border-radius: 6px; background: var(--surface-hi); }
  .visually-hidden { position: absolute; inline-size: 1px; block-size: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  .section-reset { display: flex; justify-content: flex-end; padding-block: var(--space-4); border-block-start: 1px solid var(--separator); }
</style>
