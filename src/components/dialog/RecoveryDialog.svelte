<script lang="ts">
  import { onMount, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import DialogContainer from "./DialogContainer.svelte";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import { t } from "$lib/i18n";

  type RecoveryItem = {
    id: number;
    url: string;
    title: string;
    platform: string;
    output_dir: string;
    download_mode: string | null;
    quality: string | null;
    format_id: string | null;
    referer: string | null;
  };

  type RecoveryOutcome = { restored: number; reconciled: number; attention: number; reselect: number[] };

  let isOpen = $state(false);
  let items = $state<RecoveryItem[]>([]);
  let busy = $state(false);
  let reviewing = $state(false);
  let closeButton = $state<HTMLButtonElement>();

  // WHY: The shell already handles recovery-available. A second listener can replace the restore result.
  onMount(async () => {
    try {
      items = await invoke<RecoveryItem[]>("get_recovery_items");
      isOpen = items.length > 0;
    } catch {}
  });

  async function close() {
    if (busy) return;
    if (reviewing) {
      isOpen = false;
      return;
    }
    busy = true;
    try {
      await invoke("discard_recovery");
      items = [];
      isOpen = false;
    } finally {
      busy = false;
    }
  }

  function recoverySummary(o: RecoveryOutcome): string {
    const parts: string[] = [];
    if (o.restored > 0) parts.push($t("recovery.restored", { count: o.restored }));
    if (o.reconciled > 0) parts.push($t("recovery.reconciled", { count: o.reconciled }));
    if (o.attention > 0) parts.push($t("recovery.attention", { count: o.attention }));
    return parts.join(" · ");
  }

  async function restore() {
    if (busy) return;
    busy = true;
    try {
      const outcome = await invoke<RecoveryOutcome>("restore_recovery");
      const reselect = new Set(outcome.reselect);
      const summary = recoverySummary(outcome);
      if (summary || !reselect.size) {
        showToast(outcome.attention > 0 ? "error" : "info", summary || $t("recovery.nothing"));
      }
      items = items.filter(item => reselect.has(item.id));
      reviewing = reselect.size > 0;
      isOpen = reviewing;
      if (reviewing) {
        await tick();
        closeButton?.focus();
      }
    } catch (e: any) {
      const msg = typeof e === "string" ? e : e.message ?? "";
      if (msg) showToast("error", msg);
    } finally {
      busy = false;
    }
  }
</script>

<DialogContainer bind:isOpen titleId="recovery-title" onClose={close}>
  <h3 id="recovery-title" class="dialog-title">
    {reviewing ? $t("recovery.reselect_title") : $t("recovery.title")}
  </h3>
  <p class="dialog-body" id="recovery-message">
    {reviewing ? $t("recovery.reselect_message") : $t("recovery.message", { count: items.length })}
  </p>
  {#if items.length > 0}
    <ul class="dialog-items" class:reviewing>
      {#each (reviewing ? items : items.slice(0, 5)) as item (item.id)}
        <li class="dialog-item">
          <span class="item-platform">{item.platform}</span>
          <span class="item-title" dir="auto">{item.title}</span>
        </li>
      {/each}
      {#if !reviewing && items.length > 5}
        <li class="dialog-item dialog-item-more">
          {$t("recovery.more", { count: items.length - 5 })}
        </li>
      {/if}
    </ul>
  {/if}
  <div class="dialog-actions">
    {#if reviewing}
      <button type="button" class="btn btn-primary" bind:this={closeButton} onclick={close} aria-describedby="recovery-message">
        {$t("common.close")}
      </button>
    {:else}
      <button type="button" class="btn btn-secondary" onclick={close} disabled={busy}>
        {$t("recovery.discard")}
      </button>
      <button type="button" class="btn btn-primary" onclick={restore} disabled={busy}>
        {$t("recovery.restore")}
      </button>
    {/if}
  </div>
</DialogContainer>

<style>
  .dialog-title {
    margin: 0;
    padding: calc(var(--padding) * 1.25) calc(var(--padding) * 1.5) calc(var(--padding) * 0.75);
    font-size: 15px;
    font-weight: 600;
    color: var(--secondary);
  }

  .dialog-body {
    margin: 0;
    padding: 0 calc(var(--padding) * 1.5) calc(var(--padding) * 0.75);
    font-size: 13px;
    line-height: 1.5;
    color: var(--secondary);
    opacity: 0.85;
  }

  .dialog-items {
    list-style: none;
    margin: 0;
    padding: 0 calc(var(--padding) * 1.5) calc(var(--padding) * 1);
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 200px;
    overflow-y: auto;
  }

  .dialog-item {
    display: flex;
    gap: 8px;
    align-items: baseline;
    font-size: 12px;
    color: var(--gray);
  }

  .item-platform {
    font-weight: 600;
    color: var(--secondary);
    min-width: 70px;
  }

  .item-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .reviewing .item-title {
    white-space: normal;
    overflow-wrap: anywhere;
  }

  .dialog-item-more {
    font-style: italic;
    opacity: 0.6;
  }

  .dialog-actions {
    display: flex;
    justify-content: flex-end;
    gap: calc(var(--padding) * 0.5);
    padding: calc(var(--padding) * 0.75) calc(var(--padding) * 1.5) calc(var(--padding) * 1.25);
    border-top: none;
  }







</style>
