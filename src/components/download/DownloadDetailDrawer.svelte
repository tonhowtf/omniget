<script lang="ts">
  import { onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
  import { t } from "$lib/i18n";
  import { downloadDialogFocus } from "$lib/download-dialog-focus";
  import { platformDisplayName } from "$lib/platform-display-names";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import Toast from "#components/toast/Toast.svelte";
  import {
    formatBytes,
    formatSpeed,
    formatEta,
    type GenericDownloadItem,
  } from "$lib/stores/download-store.svelte";
  import SegmentProgressBar from "./SegmentProgressBar.svelte";
  import FileTreePicker, { type FileTreeEntry } from "./FileTreePicker.svelte";

  type ChecksumResult = {
    algorithm: string;
    hash: string;
    file_size: number;
    expected?: string | null;
    matched?: boolean | null;
  };

  type EditDownloadResult = {
    relinkedPartial: boolean;
    requeued: boolean;
  };

  let {
    item,
    onClose,
  }: {
    item: GenericDownloadItem | null;
    onClose: () => void;
  } = $props();

  let algorithm = $state("sha256");
  let expectedHash = $state("");
  let hashing = $state(false);
  let hashPct = $state(0);
  let hashResult = $state<ChecksumResult | null>(null);
  let hashError = $state<string | null>(null);
  let unlistenChecksum: (() => void) | null = null;

  let editUrl = $state("");
  let editDir = $state("");
  let editFilename = $state("");
  let editReferer = $state("");
  let editUserAgent = $state("");
  let editHeadersText = $state("");
  let editProxy = $state("");
  let savingEdit = $state(false);

  let torrentFiles = $state<FileTreeEntry[]>([]);
  let selectedTorrent = $state(new Set<number>());
  let loadingTorrent = $state(false);
  let updatingTorrent = $state(false);
  let lastItemId = $state<number | null>(null);

  $effect(() => {
    const id = item?.id ?? null;
    if (id === lastItemId) return;
    lastItemId = id;
    hashResult = null;
    hashError = null;
    hashPct = 0;
    expectedHash = "";
    editUrl = item?.url ?? "";
    editDir = "";
    editFilename = item?.name ?? "";
    editReferer = "";
    editUserAgent = "";
    editHeadersText = "";
    editProxy = "";
    torrentFiles = [];
    selectedTorrent = new Set();
  });

  onDestroy(() => {
    unlistenChecksum?.();
  });

  async function copyText(text: string) {
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      showToast("success", $t("downloads.detail.copied") as string);
    } catch {
      showToast("error", $t("common.error") as string);
    }
  }

  async function runChecksum() {
    if (!item?.filePath || hashing) return;
    hashing = true;
    hashError = null;
    hashResult = null;
    hashPct = 0;
    unlistenChecksum?.();
    try {
      unlistenChecksum = await listen<{ path: string; percent: number }>(
        "checksum-progress",
        (ev) => {
          if (ev.payload.path === item?.filePath) {
            hashPct = ev.payload.percent;
          }
        },
      );
    } catch {}
    try {
      const exp = expectedHash.trim();
      hashResult = await invoke<ChecksumResult>("compute_download_checksum", {
        path: item.filePath,
        algorithm: exp ? null : algorithm,
        expected: exp || null,
      });
      hashPct = 100;
    } catch (e: unknown) {
      hashError = typeof e === "string" ? e : (e as { message?: string })?.message ?? ($t("common.error") as string);
    } finally {
      hashing = false;
      unlistenChecksum?.();
      unlistenChecksum = null;
    }
  }

  function parseHeaders(raw: string): Record<string, string> | null {
    const out: Record<string, string> = {};
    for (const line of raw.split(/\r?\n/)) {
      const idx = line.indexOf(":");
      if (idx <= 0) continue;
      const k = line.slice(0, idx).trim();
      const v = line.slice(idx + 1).trim();
      if (k) out[k] = v;
    }
    return Object.keys(out).length > 0 ? out : null;
  }

  async function pickEditDir() {
    try {
      const chosen = await openFileDialog({ directory: true, multiple: false });
      if (typeof chosen === "string") editDir = chosen;
    } catch {}
  }

  async function submitEdit(requeue: boolean) {
    if (!item || savingEdit) return;
    savingEdit = true;
    try {
      const res = await invoke<EditDownloadResult>("edit_download_task", {
        downloadId: item.id,
        url: editUrl.trim() || null,
        outputDir: editDir.trim() || null,
        filename: editFilename.trim() || null,
        headers: parseHeaders(editHeadersText),
        userAgent: editUserAgent.trim() || null,
        referer: editReferer.trim() || null,
        proxy: editProxy.trim() || null,
        requeue,
      });
      showToast(
        "success",
        res.relinkedPartial
          ? ($t("downloads.detail.edit_relinked") as string)
          : ($t("downloads.detail.edit_saved") as string),
      );
    } catch (e: unknown) {
      const msg = typeof e === "string" ? e : (e as { message?: string })?.message ?? ($t("common.error") as string);
      showToast("error", msg);
    } finally {
      savingEdit = false;
    }
  }

  async function loadTorrentFiles() {
    if (!item?.url || loadingTorrent) return;
    loadingTorrent = true;
    try {
      const entries = await invoke<{ index: number; path: string; size_bytes: number }[]>(
        "torrent_contents",
        { url: item.url },
      );
      torrentFiles = entries;
      selectedTorrent = new Set(entries.map((e) => e.index));
    } catch (e: unknown) {
      const msg = typeof e === "string" ? e : (e as { message?: string })?.message ?? ($t("common.error") as string);
      showToast("error", msg);
    } finally {
      loadingTorrent = false;
    }
  }

  async function applyTorrentFiles() {
    if (!item || updatingTorrent || selectedTorrent.size === 0) return;
    updatingTorrent = true;
    try {
      await invoke("torrent_update_files", {
        downloadId: item.id,
        fileIndices: [...selectedTorrent].sort((a, b) => a - b),
      });
      showToast("success", $t("downloads.detail.torrent_updated") as string);
    } catch (e: unknown) {
      const msg = typeof e === "string" ? e : (e as { message?: string })?.message ?? ($t("common.error") as string);
      showToast("error", msg);
    } finally {
      updatingTorrent = false;
    }
  }

</script>

{#if item}
  <dialog
    use:downloadDialogFocus={onClose}
    class="drawer-backdrop"
    aria-modal="true"
    aria-label={$t("downloads.detail.drawer_title") as string}
    aria-describedby="download-detail-name download-detail-status"
    onclick={(event) => { if (event.target === event.currentTarget) onClose(); }}
    oncancel={(event) => { event.preventDefault(); onClose(); }}
  >
    <aside class="drawer-panel">
      <header class="drawer-head">
        <div class="drawer-head-text">
          <h3 id="download-detail-name">{item.name}</h3>
          <span id="download-detail-status" class="drawer-sub">{platformDisplayName(item.platform, item.url)} · {$t(`downloads.status.${item.status}`)}</span>
        </div>
        <button type="button" class="icon-close" aria-label={$t("common.close") as string} onclick={onClose}>×</button>
      </header>

      <div class="drawer-body">
        <section class="drawer-section">
          <h4>{$t("downloads.detail.metadata")}</h4>
          <dl class="meta-grid">
            {#if item.totalBytes || item.downloadedBytes}
              <dt>{$t("downloads.detail.size")}</dt>
              <dd>{formatBytes(item.downloadedBytes)}{#if item.totalBytes} / {formatBytes(item.totalBytes)}{/if}</dd>
            {/if}
            {#if item.speed > 0}
              <dt>{$t("downloads.detail.speed")}</dt>
              <dd>{formatSpeed(item.speed)}{#if formatEta(item.etaSeconds)} · ETA {formatEta(item.etaSeconds)}{/if}</dd>
            {/if}
            {#if item.url}
              <dt id="download-detail-url">{$t("downloads.detail.url")}</dt>
              <dd class="copy-row">
                <code dir="ltr">{item.url}</code>
                <button type="button" class="btn btn-secondary btn-sm" aria-describedby="download-detail-url" onclick={() => copyText(item.url ?? "")}>{$t("settings.bridge.copy")}</button>
              </dd>
            {/if}
            {#if item.filePath}
              <dt id="download-detail-path">{$t("downloads.detail.path")}</dt>
              <dd class="copy-row">
                <code dir="ltr">{item.filePath}</code>
                <button type="button" class="btn btn-secondary btn-sm" aria-describedby="download-detail-path" onclick={() => copyText(item.filePath ?? "")}>{$t("settings.bridge.copy")}</button>
              </dd>
            {/if}
          </dl>
        </section>

        {#if item.segments && item.segments.length > 0}
          <section class="drawer-section">
            <h4>{$t("downloads.detail.segments_label", { count: item.segments.length })}</h4>
            <SegmentProgressBar segments={item.segments} totalBytes={item.totalBytes} paused={item.status === "paused"} />
          </section>
        {/if}

        {#if item.status === "complete" && item.filePath}
          <section class="drawer-section">
            <h4 id="download-detail-checksum">{$t("downloads.detail.checksum_title")}</h4>
            <div class="checksum-controls">
              <select class="select" bind:value={algorithm} aria-label={$t("downloads.detail.checksum_algorithm") as string}>
                <option value="sha256">SHA-256</option>
                <option value="md5">MD5</option>
                <option value="sha1">SHA-1</option>
                <option value="sha512">SHA-512</option>
                <option value="blake3">BLAKE3</option>
              </select>
              <button type="button" class="btn btn-primary btn-sm" disabled={hashing} onclick={runChecksum}>
                {hashing ? `${hashPct}%` : $t("downloads.detail.checksum_verify")}
              </button>
            </div>
            <input
              type="text"
              class="input-text"
              dir="ltr"
              spellcheck="false"
              bind:value={expectedHash}
              placeholder={$t("downloads.detail.checksum_expected_placeholder") as string}
            />
            {#if hashing}
              <div class="hash-progress"><div class="hash-progress-fill" style:width="{hashPct}%"></div></div>
            {/if}
            {#if hashError}
              <p class="drawer-error" role="alert">{hashError}</p>
            {/if}
            {#if hashResult}
              <div class="hash-result">
                <div class="copy-row">
                  <code dir="ltr">{hashResult.algorithm.toUpperCase()}: {hashResult.hash}</code>
                  <button type="button" class="btn btn-secondary btn-sm" aria-describedby="download-detail-checksum" onclick={() => copyText(hashResult?.hash ?? "")}>{$t("settings.bridge.copy")}</button>
                </div>
                {#if hashResult.matched === true}
                  <span class="badge-ok">{$t("downloads.detail.checksum_match")}</span>
                {:else if hashResult.matched === false}
                  <span class="badge-err">{$t("downloads.detail.checksum_mismatch")}</span>
                {/if}
              </div>
            {/if}
          </section>
        {/if}

        {#if item.platform !== "mcp_worker" && (item.status === "downloading" || item.status === "paused" || item.status === "error" || item.status === "queued")}
          <section class="drawer-section">
            <h4>{$t("downloads.detail.edit_title")}</h4>
            <p class="drawer-hint">{$t("downloads.detail.edit_hint")}</p>
            <label class="field">
              <span>{$t("downloads.detail.url")}</span>
              <input type="text" class="input-text" dir="ltr" spellcheck="false" bind:value={editUrl} />
            </label>
            <label class="field">
              <span>{$t("downloads.detail.filename")}</span>
              <input type="text" class="input-text" dir="ltr" spellcheck="false" bind:value={editFilename} />
            </label>
            <label class="field">
              <span>{$t("downloads.detail.output_dir")}</span>
              <div class="copy-row">
                <input type="text" class="input-text" dir="ltr" spellcheck="false" bind:value={editDir} placeholder={$t("downloads.detail.keep_current") as string} />
                <button type="button" class="btn btn-secondary btn-sm" onclick={pickEditDir}>{$t("settings.download.choose_folder")}</button>
              </div>
            </label>
            <label class="field">
              <span>{$t("omnibox.referer_label")}</span>
              <input type="text" class="input-text" dir="ltr" spellcheck="false" bind:value={editReferer} />
            </label>
            <label class="field">
              <span>{$t("settings.advanced.user_agent")}</span>
              <input type="text" class="input-text" dir="ltr" spellcheck="false" bind:value={editUserAgent} />
            </label>
            <label class="field">
              <span>{$t("settings.proxy.title")}</span>
              <input type="text" class="input-text" dir="ltr" spellcheck="false" bind:value={editProxy} placeholder="http://127.0.0.1:7890" />
            </label>
            <label class="field">
              <span>{$t("downloads.detail.custom_headers")}</span>
              <textarea class="input-text" rows="2" dir="ltr" spellcheck="false" bind:value={editHeadersText} placeholder="Authorization: Bearer …"></textarea>
            </label>
            <div class="drawer-actions">
              <button type="button" class="btn btn-secondary btn-sm" disabled={savingEdit} onclick={() => submitEdit(false)}>
                {$t("settings.ai.save")}
              </button>
              <button type="button" class="btn btn-primary btn-sm" disabled={savingEdit} onclick={() => submitEdit(true)}>
                {$t("downloads.detail.edit_save_requeue")}
              </button>
            </div>
          </section>
        {/if}

        {#if item.platform === "magnet" && item.status !== "complete"}
          <section class="drawer-section">
            <h4>{$t("downloads.detail.torrent_files")}</h4>
            {#if torrentFiles.length === 0}
              <button type="button" class="btn btn-secondary btn-sm" disabled={loadingTorrent} onclick={loadTorrentFiles}>
                {loadingTorrent ? $t("common.loading") : $t("downloads.detail.torrent_load_files")}
              </button>
            {:else}
              <FileTreePicker
                entries={torrentFiles}
                selected={selectedTorrent}
                onChange={(next) => { selectedTorrent = next; }}
                maxHeight={200}
              />
              <button type="button" class="btn btn-primary btn-sm" disabled={updatingTorrent || selectedTorrent.size === 0} onclick={applyTorrentFiles}>
                {$t("downloads.detail.torrent_apply_files")}
              </button>
            {/if}
          </section>
        {/if}
      </div>
    </aside>
    <Toast modal />
  </dialog>
{/if}

<style>
  .drawer-backdrop[open] {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: flex;
    justify-content: flex-end;
    width: 100%;
    height: 100%;
    max-width: none;
    max-height: none;
    margin: 0;
    padding: 0;
    border: none;
    color: inherit;
    background: color-mix(in srgb, var(--bg, #000) 55%, transparent);
  }

  .drawer-backdrop::backdrop {
    background: transparent;
  }

  .drawer-panel {
    position: relative;
    z-index: 1;
    width: min(440px, 92vw);
    height: 100%;
    background: var(--surface);
    border-inline-start: var(--hairline) solid var(--content-border);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .drawer-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-4);
    border-bottom: var(--hairline) solid var(--separator);
  }

  .drawer-head-text {
    min-width: 0;
    flex: 1;
  }

  .drawer-head h3 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
    color: var(--text);
    overflow-wrap: anywhere;
  }

  .drawer-sub {
    font-size: var(--text-xs, 11px);
    color: var(--text-dim);
  }

  .icon-close {
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 20px;
    line-height: 1;
    padding: 4px 8px;
    cursor: pointer;
    border-radius: var(--radius-sm);
  }

  .icon-close:hover {
    background: var(--fill-1);
    color: var(--text);
  }

  .drawer-body {
    flex: 1;
    overflow-y: auto;
    padding: var(--space-4);
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .drawer-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding-bottom: var(--space-3);
    border-bottom: var(--hairline) solid var(--separator);
  }

  .drawer-section:last-child {
    border-bottom: none;
  }

  .drawer-section h4 {
    margin: 0;
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text);
  }

  .drawer-hint {
    margin: 0;
    font-size: var(--text-xs, 11px);
    color: var(--text-dim);
  }

  .meta-grid {
    margin: 0;
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: var(--space-1) var(--space-3);
    font-size: var(--text-sm);
  }

  .meta-grid dt {
    color: var(--text-dim);
  }

  .meta-grid dd {
    margin: 0;
    color: var(--text);
    min-width: 0;
  }

  .copy-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  .copy-row code {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
    font-family: var(--font-mono, ui-monospace, monospace);
    font-size: 11px;
    color: var(--text-muted);
  }

  .checksum-controls {
    display: flex;
    gap: var(--space-2);
    align-items: center;
  }

  .hash-progress {
    height: 4px;
    border-radius: var(--radius-full);
    background: var(--fill-2);
    overflow: hidden;
  }

  .hash-progress-fill {
    height: 100%;
    background: var(--accent);
  }

  .hash-result {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-2);
    border-radius: var(--radius-sm);
    background: var(--surface-mut);
  }

  .badge-ok {
    font-size: var(--text-xs, 11px);
    font-weight: 600;
    color: var(--success);
  }

  .badge-err,
  .drawer-error {
    margin: 0;
    font-size: var(--text-xs, 11px);
    font-weight: 600;
    color: var(--error);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: var(--text-xs, 11px);
    color: var(--text-dim);
  }

  .drawer-actions {
    display: flex;
    gap: var(--space-2);
    flex-wrap: wrap;
  }
</style>
