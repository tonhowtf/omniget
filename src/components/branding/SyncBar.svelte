<script lang="ts">
  import { t, locale } from "$lib/i18n";
  import timeAgo from "$lib/time-ago";
  import { branding } from "$lib/branding/workspace.svelte";
  import StatusIcon from "#components/converter/StatusIcon.svelte";

  let open = $state(false);
  let url = $state("");
  let user = $state("");
  let password = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);

  let st = $derived(branding.status);
  let when = $derived(st.lastSync ? timeAgo(st.lastSync, $locale) : "");

  function start() {
    url = st.url;
    user = st.user;
    password = "";
    error = null;
    open = true;
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    error = await branding.connect(url, user, password);
    busy = false;
    password = "";
    if (!error) open = false;
  }
</script>

<div class="bs">
  <div class="bs-row">
    <span class="bs-dot" class:bs-on={st.connected} aria-hidden="true"></span>
    <div class="bs-copy">
      <strong>{$t("branding.sync.title")}</strong>
      {#if st.connected}
        <span class="bs-dim">
          {$t("branding.sync.on", { user: st.user })} ·
          {#if branding.syncState === "syncing"}{$t("branding.sync.syncing")}{:else if when}{$t("branding.sync.last", { time: when })}{:else}{$t("branding.sync.never")}{/if}
        </span>
      {:else}
        <span class="bs-dim">{$t("branding.sync.off")}</span>
      {/if}
    </div>
    <div class="bs-actions">
      {#if st.connected}
        <button type="button" class="btn btn-secondary btn-sm" disabled={branding.syncState === "syncing"} onclick={() => branding.syncNow()}>{$t("branding.sync.now")}</button>
        <button type="button" class="btn btn-ghost btn-sm" onclick={() => branding.disconnect()}>{$t("branding.sync.disconnect")}</button>
      {:else if !open}
        <button type="button" class="btn btn-primary btn-sm" onclick={start}>{$t("branding.sync.connect")}</button>
      {/if}
    </div>
  </div>

  {#if branding.syncState === "error" && branding.syncError}
    <p class="bs-error" role="alert"><StatusIcon name="failed" size={13} /> {$t("branding.sync.error", { error: branding.syncError })}</p>
  {:else if !st.connected && st.lastError}
    <p class="bs-error" role="alert"><StatusIcon name="warning" size={13} /> {st.lastError}</p>
  {/if}

  {#if open && !st.connected}
    <form class="bs-form" onsubmit={submit}>
      <label class="field bs-wide">
        <span class="field-label">{$t("branding.sync.url")}</span>
        <input class="input" type="url" required placeholder="https://" bind:value={url} autocomplete="url" />
      </label>
      <label class="field">
        <span class="field-label">{$t("branding.sync.user")}</span>
        <input class="input" type="text" required bind:value={user} autocomplete="username" />
      </label>
      <label class="field">
        <span class="field-label">{$t("branding.sync.password")}</span>
        <input class="input" type="password" required bind:value={password} autocomplete="current-password" />
      </label>
      <p class="field-hint bs-wide">{$t("branding.sync.password_hint")}</p>
      {#if error}<p class="field-error bs-wide" role="alert">{error}</p>{/if}
      <div class="bs-form-actions bs-wide">
        <button type="button" class="btn btn-ghost btn-sm" onclick={() => (open = false)}>{$t("branding.cancel")}</button>
        <button type="submit" class="btn btn-primary btn-sm" disabled={busy}>{busy ? $t("branding.sync.connecting") : $t("branding.sync.connect")}</button>
      </div>
    </form>
  {/if}
</div>

<style>
  .bs {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
  }

  .bs-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .bs-dot {
    width: 8px;
    height: 8px;
    flex-shrink: 0;
    border-radius: 50%;
    background: var(--text-dim);
  }

  .bs-dot.bs-on {
    background: var(--success);
  }

  .bs-copy {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 200px;
    font-size: var(--text-sm);
    color: var(--text);
  }

  .bs-dim {
    color: var(--text-dim);
    overflow-wrap: anywhere;
  }

  .bs-actions {
    display: flex;
    gap: var(--space-2);
  }

  .bs-error {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin: 0;
    font-size: var(--text-sm);
    color: var(--error);
    overflow-wrap: anywhere;
  }

  .bs-form {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-3);
  }

  .bs-wide {
    grid-column: 1 / -1;
    margin: 0;
  }

  .bs-form-actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }

  @media (max-width: 560px) {
    .bs-form {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
