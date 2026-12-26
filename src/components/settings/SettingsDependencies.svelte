<script lang="ts">
  import { onMount, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { t } from "$lib/i18n";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import Modal from "#components/music/Modal.svelte";
  import SettingRow from "./rebrand/SettingRow.svelte";
  import SettingsEmptyState from "./rebrand/SettingsEmptyState.svelte";

  type BrowserExtStatus = {
    browser: string;
    supported: boolean;
    bundled_version: string | null;
    installable: boolean;
    install_hint_key: string;
    store_url: string | null;
    zip_url?: string | null;
  };

  function hintFor(key: string): string {
    if (key === "chrome") return $t("settings.browser_ext.hint_chrome") as string;
    if (key === "firefox") return $t("settings.browser_ext.hint_firefox") as string;
    if (key === "safari") return $t("settings.browser_ext.hint_safari") as string;
    return "";
  }

  let extStatuses = $state<BrowserExtStatus[]>([]);
  let extensionsLoading = $state(true);
  let extensionsError = $state(false);
  let installTrigger: HTMLButtonElement | undefined;
  let busyBrowser = $state<string | null>(null);
  let installModal = $state<{ browser: string; path: string; hint: string } | null>(null);

  async function loadExtensions() {
    extensionsLoading = true;
    extensionsError = false;
    try { extStatuses = await invoke<BrowserExtStatus[]>("browser_extension_status"); }
    catch { extensionsError = true; }
    finally { extensionsLoading = false; }
  }
  onMount(() => {
    void loadExtensions();
  });

  async function exportExtension(browser: string, trigger: HTMLButtonElement) {
    if (busyBrowser) return;
    installTrigger = trigger;
    busyBrowser = browser;
    try {
      const res = await invoke<{ path: string; version: string | null; browser: string }>(
        "browser_extension_export",
        { browser },
      );
      const status = extStatuses.find((s) => s.browser === browser);
      installModal = {
        browser,
        path: res.path,
        hint: status ? hintFor(status.install_hint_key) : "",
      };
    } catch (e) {
      showToast("error", e instanceof Error ? e.message : String(e));
    } finally {
      busyBrowser = null;
    }
  }

  async function openFolder(path: string) {
    try {
      await invoke("browser_extension_open_folder", { path });
    } catch (e) {
      showToast("error", e instanceof Error ? e.message : String(e));
    }
  }

  function closeInstall() {
    installModal = null;
    void tick().then(() => installTrigger?.focus());
  }

  function browserLabel(b: string): string {
    if (b === "chrome") return "Chrome / Edge / Brave";
    if (b === "firefox") return "Firefox";
    if (b === "safari") return "Safari";
    return b;
  }
</script>

<div class="ext-install" aria-busy={extensionsLoading}>
  {#if extensionsLoading}
    <p class="muted" role="status">{$t("settings.rebrand.state.loading")}</p>
  {:else if extensionsError}
    <SettingsEmptyState error title={$t("settings.dependencies.load_failed")} onRetry={() => void loadExtensions()} />
  {:else}
    {#each extStatuses as ext (ext.browser)}
      <SettingRow id={`browser-ext-${ext.browser}`} label={browserLabel(ext.browser)}
        help={ext.zip_url ? $t("settings.browser_ext.zip_help") : ext.bundled_version ? $t("settings.browser_ext.bundled_version", { version: ext.bundled_version }) : hintFor(ext.install_hint_key)}>
        {#snippet control({ id, describedBy })}
          {#if ext.installable}
            <button {id} type="button" class="btn btn-secondary btn-sm" aria-describedby={describedBy} disabled={busyBrowser !== null}
              onclick={(e) => exportExtension(ext.browser, e.currentTarget)}>
              {busyBrowser === ext.browser ? $t("settings.browser_ext.extracting") : $t("settings.browser_ext.update_install")}
            </button>
          {:else if ext.zip_url}
            <a {id} class="btn btn-secondary btn-sm" aria-describedby={describedBy} href={ext.zip_url} target="_blank" rel="noreferrer">{$t("settings.browser_ext.download_zip")}</a>
          {:else if ext.store_url}
            <a {id} class="btn btn-secondary btn-sm" aria-describedby={describedBy} href={ext.store_url} target="_blank" rel="noreferrer">{$t("settings.browser_ext.open_store")}</a>
          {:else}
            <span {id} class="muted small">{$t("settings.browser_ext.unavailable")}</span>
          {/if}
        {/snippet}
      </SettingRow>
    {/each}
  {/if}
</div>

{#if installModal}
  <Modal title={$t("settings.browser_ext.install_title", { browser: browserLabel(installModal.browser) })} width={560} onclose={closeInstall}>
    <div class="body">
      <p>{$t("settings.browser_ext.extracted_to")}</p>
      <code class="path" dir="ltr">{installModal.path}</code>
      <button class="button" onclick={() => openFolder(installModal!.path)}>{$t("settings.browser_ext.open_folder")}</button>
      <h3>{$t("settings.browser_ext.install_steps")}</h3>
      <p class="hint">{installModal.hint}</p>
      <h3>{$t("settings.browser_ext.already_installed")}</h3>
      <ol class="hint">
        <li>{$t("settings.browser_ext.step_reload", { page: installModal.browser === "firefox" ? "about:debugging" : "chrome://extensions" })}</li>
        <li>{$t("settings.browser_ext.step_pair")}</li>
      </ol>
    </div>
    <div class="foot"><button class="button" onclick={closeInstall}>{$t("common.close")}</button></div>
  </Modal>
{/if}

<style>
  .muted, .hint { color: var(--text-muted); font-size: var(--text-sm); line-height: var(--leading-base); margin: 0 0 var(--space-2); }
  ol.hint { margin: 0; padding-inline-start: var(--space-5); display: flex; flex-direction: column; gap: var(--space-1); }
  .small { font-size: var(--text-xs); }
  .ext-install { display: flex; flex-direction: column; min-inline-size: 0; }
  .body { display: flex; flex-direction: column; gap: var(--space-3); }
  .body h3 { margin: var(--space-2) 0 0; font-size: var(--text-base); }
  .body p { margin: 0; line-height: var(--leading-base); }
  .path { display: block; padding: var(--space-2) var(--space-3); background: var(--control-bg); color: var(--text); border: 1px solid var(--content-border); border-radius: var(--radius-sm); font-family: var(--font-mono); font-size: var(--text-sm); word-break: break-all; }
  .foot { padding-top: var(--space-4); display: flex; justify-content: flex-end; }
</style>
