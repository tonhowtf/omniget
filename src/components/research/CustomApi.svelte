<script lang="ts">
  import { t } from "$lib/i18n";
  import * as api from "$lib/research/api";
  import type { DevtoolsError } from "$lib/devtools/types";
  import ErrorNotice from "#components/devtools/ErrorNotice.svelte";

  let { customUrl, onchanged }: { customUrl: string | null; onchanged: (status: api.KeyStatus) => void } = $props();

  let open = $state(false);
  let url = $state("");
  let key = $state("");
  let busy = $state(false);
  let error = $state<DevtoolsError | null>(null);

  $effect(() => {
    url = customUrl ?? "";
  });

  // WHY: only the person may change where the key goes. Agents drive the window with scripted events, which are never trusted.
  async function change(event: Event, work: () => Promise<api.KeyStatus>) {
    if (!event.isTrusted || busy) return;
    busy = true;
    try {
      onchanged(await work());
      key = "";
      error = null;
    } catch (e) {
      error = api.parseError(e);
    } finally {
      busy = false;
    }
  }

  function save(event: Event) {
    if (url.trim()) void change(event, () => api.customApiSet(url, key));
  }

  function enter(event: KeyboardEvent) {
    if (event.key === "Enter" && !event.isComposing) save(event);
  }
</script>

<details class="dv-details" bind:open>
  <summary>{$t("research.advanced")}</summary>
  {#if open}
    <div class="dv-stack" role="group" aria-label={$t("research.api_title") as string} data-agent-sensitive>
      <p class="dv-meta">{$t("research.api_note")}</p>
      <div class="dv-row">
        <label class="dv-field wide">
          {$t("research.api_url_label")}
          <input class="input dv-mono" type="url" bind:value={url} onkeydown={enter} placeholder="https://api.example.com" autocomplete="off" spellcheck="false" />
        </label>
        <label class="dv-field wide">
          {$t("research.api_key_label")}
          <input class="input dv-mono" type="password" bind:value={key} onkeydown={enter} placeholder={$t(customUrl ? "research.api_key_keep" : "research.api_key_placeholder") as string} autocomplete="off" spellcheck="false" />
        </label>
        <button type="button" class="btn btn-primary" disabled={!url.trim() || busy} onclick={save}>
          {#if busy}<span class="spinner" aria-hidden="true"></span>{/if}
          {$t("research.api_save")}
        </button>
        {#if customUrl}
          <button type="button" class="btn btn-ghost" disabled={busy} onclick={(event) => void change(event, api.customApiClear)}>{$t("research.api_remove")}</button>
        {/if}
      </div>
      <p class="dv-meta">{$t("research.api_key_note")}</p>
      {#if error}<ErrorNotice {error} />{/if}
    </div>
  {/if}
</details>
