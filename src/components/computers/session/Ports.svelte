<script lang="ts">
  import { open as openLink } from "@tauri-apps/plugin-shell";
  import { t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import { explain } from "$lib/computers/explain";
  import type { Tunnel } from "$lib/computers/types";
  import DialogContainer from "#components/dialog/DialogContainer.svelte";
  import CIcon from "../CIcon.svelte";

  let { pin, name, isOpen = $bindable(false) }: { pin: string; name: string; isOpen?: boolean } = $props();

  let port = $state<number | null>(3000);
  let host = $state("localhost");
  let here = $state<number | null>(null);
  let advanced = $state(false);
  let error = $state("");
  let tunnels = $state.raw<Tunnel[]>([]);
  let valid = $derived(port !== null && port > 0 && port < 65536 && host.trim().length > 0);

  $effect(() => {
    if (isOpen) void refresh();
  });

  async function refresh() {
    tunnels = (await api.tunnels().catch(() => [])).filter((tunnel) => tunnel.pin === pin);
  }

  async function add(e: SubmitEvent) {
    e.preventDefault();
    if (!valid || port === null) return;
    error = "";
    try {
      await api.openTunnel(pin, here ?? 0, host.trim(), port);
      await refresh();
    } catch (e) {
      error = explain(e);
    }
  }

  async function remove(id: string) {
    await api.closeTunnel(id).catch(() => {});
    await refresh();
  }
</script>

<DialogContainer bind:isOpen titleId="ports-title">
  <div class="ports">
    <h2 id="ports-title" class="dialog-title">{$t("computers.ports.title", { name })}</h2>
    <p class="dialog-body">{$t("computers.ports.hint")}</p>
    <form onsubmit={add}>
      <label class="field">
        <span class="field-label">{$t("computers.ports.port", { name })}</span>
        <input class="input" type="number" min="1" max="65535" bind:value={port} />
      </label>
      {#if advanced}
        <label class="field">
          <span class="field-label">{$t("computers.ports.address")}</span>
          <input class="input" type="text" spellcheck="false" bind:value={host} />
        </label>
        <label class="field">
          <span class="field-label">{$t("computers.ports.here")}</span>
          <input class="input" type="number" min="0" max="65535" placeholder={$t("computers.ports.any")} bind:value={here} />
        </label>
      {/if}
      <button class="btn btn-primary" disabled={!valid}>{$t("computers.ports.add")}</button>
    </form>
    {#if !advanced}
      <button class="btn btn-ghost btn-sm more" onclick={() => (advanced = true)}>{$t("computers.ports.options")}</button>
    {/if}
    {#if error}<p class="field-error" role="alert">{error}</p>{/if}
    {#if tunnels.length > 0}
      <ul class="group">
        {#each tunnels as tunnel (tunnel.id)}
          <li class="group-row">
            <span class="group-row-content">
              <span class="group-row-title">localhost:{tunnel.localPort}</span>
              <span class="group-row-sub">{$t("computers.ports.goes_to", { target: `${tunnel.host}:${tunnel.port}`, name })}</span>
            </span>
            <button class="btn btn-secondary btn-sm" onclick={() => void openLink(`http://localhost:${tunnel.localPort}`)}>
              {$t("computers.ports.browser")}
            </button>
            <button class="btn btn-ghost btn-sm btn-icon" aria-label={$t("computers.ports.remove")} onclick={() => void remove(tunnel.id)}>
              <CIcon name="close" />
            </button>
          </li>
        {/each}
      </ul>
    {/if}
    <div class="dialog-actions">
      <button class="btn btn-secondary" onclick={() => (isOpen = false)}>{$t("computers.close")}</button>
    </div>
  </div>
</DialogContainer>

<style>
  .ports {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  form {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: var(--space-3);
  }

  .field {
    flex: 1 1 140px;
  }

  .more {
    align-self: flex-start;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
</style>
