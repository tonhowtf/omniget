<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import { explain } from "$lib/computers/explain";
  import { Folder } from "$lib/computers/folder.svelte";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import CIcon from "../CIcon.svelte";

  let {
    pin,
    name,
    onpick,
    onask,
  }: { pin: string; name: string; onpick: (path: string) => void; onask: () => void } = $props();

  const folder = new Folder(untrack(() => pin));
  let folders = $derived(folder.shown.filter((e) => e.dir));
  let making = $state(false);
  let fresh = $state("");

  onMount(() => {
    void folder.start();
    const again = () => {
      if (folder.closed) void folder.start();
    };
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  });

  async function make() {
    if (!fresh.trim()) return;
    const path = folder.join(fresh.trim());
    try {
      await api.manage(pin, { ask: "makeDir", path });
      making = false;
      fresh = "";
      await folder.open(path);
    } catch (e) {
      showToast("error", explain(e));
    }
  }
</script>

<div class="picker">
  {#if folder.closed}
    <p class="closed"><CIcon name="lock" />{$t("computers.projects.closed", { name })}</p>
    <div class="btn-row">
      <button type="button" class="btn btn-primary btn-sm" onclick={onask}>{$t("computers.projects.ask_access")}</button>
      <button type="button" class="btn btn-secondary btn-sm" onclick={() => void folder.start()}>{$t("computers.projects.again")}</button>
    </div>
  {:else}
    <div class="bar">
      <button
        type="button"
        class="btn btn-ghost btn-sm btn-icon"
        aria-label={$t("computers.files.up")}
        disabled={!folder.parent}
        onclick={() => folder.parent && void folder.open(folder.parent)}><CIcon name="up" /></button
      >
      <span class="path" title={folder.path}><bdi dir="ltr">{folder.path}</bdi></span>
      {#if folder.busy}<span class="spinner spinner-sm" aria-hidden="true"></span>{/if}
      <button type="button" class="btn btn-ghost btn-sm" onclick={() => (making = !making)}><CIcon name="plus" />{$t("computers.files.new_folder")}</button>
    </div>
    {#if making}
      <div class="bar">
        <!-- svelte-ignore a11y_autofocus -->
        <input
          class="input"
          type="text"
          maxlength="200"
          aria-label={$t("computers.files.new_folder")}
          autofocus
          bind:value={fresh}
          onkeydown={(e) => {
            if (e.key !== "Enter") return;
            e.preventDefault();
            void make();
          }}
        />
        <button type="button" class="btn btn-secondary btn-sm" disabled={!fresh.trim()} onclick={() => void make()}>
          {$t("computers.files.create")}
        </button>
      </div>
    {/if}
    {#if folder.why}<p class="field-error" role="alert">{folder.why}</p>{/if}
    <ul>
      {#each folders.slice(0, 500) as entry (entry.name)}
        <li><button type="button" onclick={() => void folder.open(folder.join(entry.name))}><CIcon name="folder" />{entry.name}</button></li>
      {:else}
        {#if !folder.busy}<li class="none">{$t("computers.files.no_folders")}</li>{/if}
      {/each}
    </ul>
    <button type="button" class="btn btn-primary btn-sm" disabled={!folder.path} onclick={() => onpick(folder.path)}>
      {$t("computers.projects.use_folder")}
    </button>
  {/if}
</div>

<style>
  .picker {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background: var(--fill-1);
  }

  .bar {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .bar .input {
    flex: 1;
    min-width: 0;
  }

  .path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-size: var(--text-sm);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .closed {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin: 0;
    font-size: var(--text-sm);
    text-wrap: pretty;
  }

  ul {
    height: 190px;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    border-radius: var(--radius-sm);
    background: var(--pane-bg);
    list-style: none;
  }

  li button {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    padding: 5px var(--space-3);
    border: 0;
    background: transparent;
    color: var(--text);
    font-size: var(--text-sm);
    text-align: start;
    cursor: pointer;
  }

  li button:focus-visible {
    outline: var(--focus-ring);
    outline-offset: -2px;
  }

  @media (hover: hover) {
    li button:hover {
      background: var(--fill-1);
    }
  }

  .none {
    padding: var(--space-3);
    color: var(--text-dim);
    font-size: var(--text-sm);
  }
</style>
