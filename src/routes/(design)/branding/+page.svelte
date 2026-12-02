<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "$lib/i18n";
  import { branding } from "$lib/branding/workspace.svelte";
  import { COLOR_ROLES } from "$lib/branding/api";
  import NavIcon from "#components/shell/NavIcon.svelte";
  import StatusIcon from "#components/converter/StatusIcon.svelte";
  import SyncBar from "#components/branding/SyncBar.svelte";
  import BrandEditor from "#components/branding/BrandEditor.svelte";

  function create() {
    void branding.create($t("branding.new_name") as string);
  }

  onMount(() => {
    if (branding.phase !== "ready") void branding.load();
    const flush = () => void branding.flush();
    const onHide = () => {
      if (document.visibilityState === "hidden") flush();
    };
    document.addEventListener("visibilitychange", onHide);
    window.addEventListener("pagehide", flush);
    return () => {
      document.removeEventListener("visibilitychange", onHide);
      window.removeEventListener("pagehide", flush);
      branding.dispose();
    };
  });
</script>

<section class="br" aria-busy={branding.phase === "loading"}>
  <header class="br-head">
    <NavIcon icon="branding" size={56} />
    <div class="br-head-copy">
      <h1>{$t("branding.title")}</h1>
      <p class="br-subtitle">{$t("branding.subtitle")}</p>
    </div>
    <div class="br-save" aria-live="polite">
      {#if branding.saveState === "saving"}
        <StatusIcon name="running" size={12} /><span>{$t("branding.save.saving")}</span>
      {:else if branding.saveState === "saved"}
        <StatusIcon name="done" size={13} /><span>{$t("branding.save.saved")}</span>
      {:else if branding.saveState === "error"}
        <StatusIcon name="failed" size={13} /><span title={branding.saveError ?? ""}>{$t("branding.save.error")}</span>
        <button type="button" class="btn btn-ghost btn-sm" onclick={() => branding.touch()}>{$t("branding.retry")}</button>
      {/if}
    </div>
  </header>

  {#if branding.saveState === "error" && branding.saveError}
    <p class="br-error" role="alert">{branding.saveError}</p>
  {/if}

  {#if branding.movedAside}
    <div class="br-notice" role="alert">
      <StatusIcon name="warning" />
      <p>{$t("branding.moved_aside", { path: branding.movedAside })}</p>
      <button type="button" class="btn btn-ghost btn-sm" onclick={() => (branding.movedAside = null)}>{$t("branding.dismiss")}</button>
    </div>
  {/if}

  {#if branding.phase === "loading"}
    <div class="br-state">
      <span class="spinner" aria-hidden="true"></span>
      <p role="status">{$t("branding.loading")}</p>
    </div>
  {:else if branding.phase === "error"}
    <div class="br-state" role="alert">
      <StatusIcon name="failed" size={22} />
      <h2>{$t("branding.load_error_title")}</h2>
      <p>{branding.loadError}</p>
      <button type="button" class="btn btn-primary" onclick={() => branding.load()}>{$t("branding.retry")}</button>
    </div>
  {:else}
    <SyncBar />

    {#if !branding.active}
      <div class="br-state">
        <div class="br-first-art" aria-hidden="true">
          {#each ["var(--blue)", "var(--orange)", "var(--purple)", "var(--teal)"] as c, i (i)}<span style:background={c}></span>{/each}
        </div>
        <h2>{$t("branding.first_title")}</h2>
        <p>{$t("branding.first_body")}</p>
        <button type="button" class="btn btn-primary" onclick={create}>{$t("branding.first_create")}</button>
      </div>
    {:else}
      <div class="br-body">
        <nav class="br-list" aria-label={$t("branding.list_label")}>
          {#each branding.brands as b (b.id)}
            <button type="button" class="br-item" class:br-item-on={b.id === branding.activeId} aria-current={b.id === branding.activeId} onclick={() => branding.select(b.id)}>
              <span class="br-item-sw" aria-hidden="true">
                {#each COLOR_ROLES.slice(0, 3) as role (role)}<span style:background={b.visual.cores[role]}></span>{/each}
              </span>
              <span class="br-item-name">{b.nome}</span>
              {#if b.padrao}<span class="tag tag-accent">{$t("branding.default_badge")}</span>{/if}
            </button>
          {/each}
          <button type="button" class="btn btn-ghost btn-sm br-new" onclick={create}>{$t("branding.new")}</button>
        </nav>

        {#key branding.active.id}
          <BrandEditor brand={branding.active} />
        {/key}
      </div>
    {/if}
  {/if}
</section>

<style>
  .br {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    width: 100%;
    max-width: 1180px;
    margin-inline: auto;
    padding: var(--space-4) var(--space-5) var(--space-9);
  }

  .br-head {
    display: flex;
    align-items: center;
    gap: var(--space-4);
  }

  .br-head-copy {
    flex: 1;
    min-width: 0;
  }

  .br-head h1 {
    margin: 0 0 var(--space-1);
    font-family: var(--font-display);
    font-size: var(--text-2xl);
    font-weight: 700;
    letter-spacing: var(--track-tight);
    color: var(--text);
  }

  .br-subtitle {
    margin: 0;
    color: var(--text-dim);
    font-size: var(--text-base);
  }

  .br-save {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    font-size: var(--text-sm);
    color: var(--text-dim);
  }

  .br-error {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--error);
    overflow-wrap: anywhere;
  }

  .br-notice {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
  }

  .br-notice p {
    flex: 1;
    margin: 0;
    font-size: var(--text-sm);
    overflow-wrap: anywhere;
  }

  .br-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    min-height: 320px;
    padding: var(--space-7) var(--space-5);
    border-radius: var(--radius-xl);
    background: var(--surface);
    text-align: center;
  }

  .br-state h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 650;
    color: var(--text);
  }

  .br-state p {
    margin: 0;
    max-width: 460px;
    color: var(--text-dim);
    overflow-wrap: anywhere;
  }

  .br-first-art {
    display: flex;
    gap: 6px;
  }

  .br-first-art span {
    width: 28px;
    height: 28px;
    border-radius: 50%;
  }

  .br-body {
    display: grid;
    grid-template-columns: 200px minmax(0, 1fr);
    gap: var(--space-5);
    align-items: start;
  }

  .br-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .br-item {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-height: 36px;
    padding: var(--space-1) var(--space-2);
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: var(--text-sm);
    text-align: start;
    cursor: pointer;
  }

  .br-item:hover {
    background: var(--surface);
  }

  .br-item-on {
    background: var(--accent-soft);
  }

  .br-item:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }

  .br-item-sw {
    display: flex;
    flex-shrink: 0;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    overflow: hidden;
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
  }

  .br-item-sw span {
    flex: 1;
  }

  .br-item-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .br-new {
    align-self: flex-start;
    margin-top: var(--space-2);
  }

  @media (max-width: 720px) {
    .br-body {
      grid-template-columns: minmax(0, 1fr);
    }

    .br-list {
      flex-direction: row;
      flex-wrap: wrap;
    }
  }
</style>
