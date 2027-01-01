<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { goto } from "$app/navigation";
  import { open as openExternal } from "@tauri-apps/plugin-shell";
  import { t } from "$lib/i18n";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import { translateBackendError } from "$lib/error-translate";
  import { getSettings, saveSettings } from "#components/settings/settings-helpers.ts";
  import { refreshEngineStatus } from "$lib/stores/dependency-store.svelte";
  import { classifyError } from "$lib/home/friendly-error";
  import { guideSite } from "$lib/home/login-guide";
  import LoginGuide from "./LoginGuide.svelte";

  type Remedy =
    | "import_cookies"
    | "use_impersonation"
    | "set_up_pot_provider"
    | "switch_player_client"
    | "wait_and_retry"
    | "free_disk_space"
    | "update_ytdlp"
    | "none";

  type Diagnosis = { cause_key: string; remedy: Remedy; detail: string | null };

  let { error, onRetry, url, downloadId, describedBy }: { describedBy: string; error: string; onRetry?: () => void; url?: string; downloadId?: number } = $props();

  let diagnosis = $state<Diagnosis | null>(null);
  let updating = $state(false);
  let alreadyNewest = $state(false);
  let kind = $derived(classifyError(error));
  let workerFailure = $derived(kind.startsWith("worker_"));

  const RETRY_REMEDIES: Remedy[] = ["use_impersonation", "switch_player_client", "wait_and_retry"];
  const POT_GUIDE_URL = "https://github.com/yt-dlp/yt-dlp/wiki/PO-Token-Guide";

  $effect(() => {
    const stderr = error;
    diagnosis = null;
    alreadyNewest = false;
    if (!stderr || workerFailure) return;
    let active = true;
    invoke<Diagnosis | null>("diagnose_download_error", { stderr })
      .then((d) => { if (active) diagnosis = d; })
      .catch(() => {});
    return () => { active = false; };
  });

  let translated = $derived.by(() => {
    const known = translateBackendError(error, $t, $t);
    return known !== error || kind === "generic" ? known : ($t(`omnibox.err.${kind}.title`) as string);
  });
  const NEEDS_UPDATE = /extraction failed|extractor is broken|update yt-dlp/i;
  let wantsUpdate = $derived(!!onRetry && (diagnosis ? diagnosis.remedy === "update_ytdlp" : NEEDS_UPDATE.test(error)));
  const BROWSER_HELPS = /unsupported url|login|log in|sign in|cookies|members|private|403|401|forbidden|unable to extract|no video formats|extractor is broken/i;
  let browserUrl = $derived(
    !workerFailure && url && /^https?:\/\//i.test(url) && (BROWSER_HELPS.test(error) || diagnosis?.remedy === "import_cookies" || diagnosis?.remedy === "use_impersonation") ? url : null,
  );
  let showRaw = $derived(translated !== error);
  let wantsLogin = $derived(
    diagnosis ? diagnosis.remedy === "import_cookies" || diagnosis.remedy === "set_up_pot_provider" : kind === "login" || kind === "age",
  );

  let site = $derived(wantsLogin && !workerFailure ? guideSite(url) : null);

  async function openInBuiltinBrowser() {
    try {
      const source = downloadId === undefined ? (url ?? "") : await invoke<string>("get_download_source_url", { id: downloadId });
      await goto(`/global?url=${encodeURIComponent(source)}`);
    } catch {
      showToast("error", $t("downloads.history_link_expired") as string);
    }
  }

  async function updateAndRetry(useNightly = false) {
    if (updating) return;
    const target = { error, url, downloadId };
    updating = true;
    try {
      if (useNightly && !(await saveSettings({ advanced: { ytdlp_nightly: true } }))) return;
      const before = (await refreshEngineStatus())?.find((d) => d.name === "yt-dlp");
      const version = await invoke<string>("install_dependency", { name: "yt-dlp", force: before?.installed ?? false });
      if (before?.version === version && !getSettings()?.advanced.ytdlp_nightly) {
        alreadyNewest = true;
        return;
      }
      if (error === target.error && url === target.url && downloadId === target.downloadId) onRetry?.();
    } catch (e) {
      showToast("error", $t("settings.dependencies.update_failed", { name: "yt-dlp", msg: String(e) }) as string);
    } finally {
      updating = false;
    }
  }
</script>

<div class="root-cause" role="note">
  <div class="root-cause-row">
    <span class="root-cause-text" class:root-cause-text--plain={!diagnosis}>{diagnosis ? $t(diagnosis.cause_key) : translated}</span>
    {#if workerFailure}
      <a aria-describedby={describedBy} class="btn btn-secondary btn-sm" href={kind === "worker_files" ? "/settings?tab=advanced&section=dependencies" : "/"}>
        {$t(`omnibox.err.${kind}.action`)}
      </a>
    {:else if wantsLogin && !site}
      <button aria-describedby={describedBy} class="btn btn-secondary btn-sm" onclick={() => goto("/settings?tab=cookies")}>
        {$t("omnibox.err.login.action")}
      </button>
    {/if}
    {#if wantsUpdate && !alreadyNewest}
      <button aria-describedby={describedBy} class="btn btn-secondary btn-sm" class:loading={updating} onclick={() => updateAndRetry()} disabled={updating}>
        {#if updating}<span class="spinner"></span>{/if}
        {$t("error.remedy.update_ytdlp")}
      </button>
    {:else if wantsUpdate}
      <button aria-describedby={describedBy} class="btn btn-secondary btn-sm" class:loading={updating} onclick={() => updateAndRetry(true)} disabled={updating}>
        {#if updating}<span class="spinner"></span>{/if}
        {$t("error.remedy.use_nightly")}
      </button>
    {:else if diagnosis && (RETRY_REMEDIES.includes(diagnosis.remedy) || diagnosis.remedy === "set_up_pot_provider") && onRetry}
      <button aria-describedby={describedBy} class="btn btn-secondary btn-sm" onclick={onRetry}>{$t("error.remedy.retry")}</button>
    {/if}
    {#if wantsUpdate || kind === "ffmpeg" || kind === "ffmpeg_missing"}
      <a aria-describedby={describedBy} class="btn btn-ghost btn-sm" href="/settings?tab=advanced&section=dependencies">
        {$t("settings.dependencies.title")}
      </a>
    {/if}
  </div>
  {#if wantsUpdate && alreadyNewest}
    <span class="root-cause-text" role="status">{$t("error.remedy.already_newest")}</span>
  {/if}
  {#if diagnosis || showRaw}
    <details class="root-cause-details">
      <summary aria-describedby={describedBy}>{$t("downloads.error_details")}</summary>
      <code>{error}</code>
      {#if diagnosis?.remedy === "set_up_pot_provider"}
        <button aria-describedby={describedBy} class="btn btn-ghost btn-sm" onclick={() => openExternal(POT_GUIDE_URL)}>
          {$t("error.remedy.pot_guide")}
        </button>
      {/if}
    </details>
  {/if}
  {#if site}
    <LoginGuide {site} onBrowser={openInBuiltinBrowser} />
  {:else if browserUrl}
    <div class="root-cause-row">
      <span class="root-cause-text">{$t("downloads.try_builtin_browser_hint")}</span>
      <button aria-describedby={describedBy} class="btn btn-secondary btn-sm" onclick={openInBuiltinBrowser}>
        {$t("omnibox.try_builtin_browser")}
      </button>
    </div>
  {/if}
</div>

<style>
  .root-cause {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-1) 0;
  }

  .root-cause-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .root-cause-text {
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text);
  }

  .root-cause-text--plain {
    color: var(--danger);
  }

  .root-cause-details summary {
    font-size: var(--text-xs);
    color: var(--text-dim);
    cursor: pointer;
    list-style: none;
    user-select: none;
  }

  .root-cause-details summary::-webkit-details-marker {
    display: none;
  }

  .root-cause-details summary::marker {
    content: "";
  }

  @media (hover: hover) {
    .root-cause-details summary:hover {
      color: var(--text-muted);
    }
  }

  .root-cause-details code {
    display: block;
    margin-top: var(--space-1);
    padding: var(--space-2);
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    line-height: 1.45;
    color: var(--text-muted);
    background: var(--fill-1);
    border-radius: var(--radius-sm);
    white-space: pre-wrap;
    word-break: break-word;
    user-select: text;
  }
</style>
