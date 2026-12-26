<script lang="ts">
  import { t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import type { Hub } from "$lib/computers/hub.svelte";
  import { shownAddress } from "$lib/computers/names";
  import type { Computer, LinkState } from "$lib/computers/types";
  import Ask from "../Ask.svelte";
  import CIcon from "../CIcon.svelte";
  import Machine from "./Machine.svelte";
  import Trust from "./Trust.svelte";

  let { hub, state: now }: { hub: Hub; state: LinkState } = $props();

  let address = $state("");
  let chosen = $state.raw<Computer | null>(null);
  let trusting = $state(false);
  let renaming = $state(false);
  let forgetting = $state(false);
  let name = $state("");
  let blind = $derived(
    now.desktop.os === "macos" && !(now.desktop.screenRecording && now.desktop.accessibility),
  );
  let wayland = $derived(now.desktop.os === "linux" && !now.desktop.accessibility);

  function about(computer: Computer) {
    chosen = computer;
    name = computer.name;
  }

  function connect(e: SubmitEvent) {
    e.preventDefault();
    if (address.trim()) void hub.connect({ kind: "address", value: address.trim() });
  }
</script>

{#if now.keptOut}
  <div class="notice notice-warning">
    <CIcon name="warning" />
    <div class="notice-body">
      <p class="notice-text">{$t("computers.says.mac_network")}</p>
      <div class="btn-row">
        <button class="btn btn-secondary btn-sm" onclick={() => void hub.act(api.allowNetwork())}>
          {$t("computers.home.mac_network")}
        </button>
      </div>
    </div>
  </div>
{/if}

{#if now.computers.length === 0}
  <section class="first" aria-labelledby="first-title">
    <h2 id="first-title">{$t("computers.home.first")}</h2>
    <ol>
      {#each ["one", "two", "three"] as step, i (step)}
        <li><span class="number" aria-hidden="true">{i + 1}</span><span>{$t(`computers.home.step_${step}`)}</span></li>
      {/each}
    </ol>
    <p class="looking" role="status">
      <span class="spinner spinner-sm" aria-hidden="true"></span>{$t("computers.home.looking")}
    </p>
  </section>
{:else}
  <ul class="grid">
    {#each now.computers as computer (computer.pin)}
      <Machine
        {hub}
        {computer}
        ontrust={() => (about(computer), (trusting = true))}
        onrename={() => (about(computer), (renaming = true))}
        onforget={() => (about(computer), (forgetting = true))}
      />
    {/each}
  </ul>
{/if}

<form class="address" onsubmit={connect}>
  <label for="computer-address">{$t("computers.home.by_address")}</label>
  <div>
    <input
      id="computer-address"
      class="input"
      type="text"
      dir="ltr"
      placeholder="192.168.0.10"
      spellcheck="false"
      autocomplete="off"
      autocapitalize="off"
      bind:value={address}
    />
    <button class="btn btn-secondary" disabled={!address.trim()}>{$t("computers.connect")}</button>
  </div>
</form>

<section class="me" aria-labelledby="me-title">
  <h2 id="me-title" class="group-label">{$t("computers.home.this_one")}</h2>
  <div class="group">
    <div class="group-row">
      <span class="group-row-content">
        <span class="group-row-title">{now.me.name}</span>
        <span class="group-row-sub address-list">
          {now.addresses.map((ip) => shownAddress(ip, now.port)).join(" · ") || $t("computers.home.no_network")}
        </span>
      </span>
    </div>
    <div class="group-row">
      <span class="group-row-content" id="me-available">
        <span class="group-row-title">{$t("computers.home.available")}</span>
        <span class="group-row-sub">{$t("computers.home.available_hint")}</span>
      </span>
      <button
        class="toggle"
        role="switch"
        aria-checked={now.settings.available}
        aria-labelledby="me-available"
        onclick={() => void hub.change(api.setSettings({ available: !now.settings.available }))}
        ><span class="toggle-knob"></span></button
      >
    </div>
  </div>
  {#if blind}
    <div class="notice notice-warning">
      <CIcon name="warning" />
      <div class="notice-body">
        <strong class="notice-title">{$t("computers.home.mac_title")}</strong>
        <p class="notice-text">{$t("computers.home.mac_hint")}</p>
        <div class="btn-row">
          {#if !now.desktop.screenRecording}
            <button class="btn btn-secondary btn-sm" onclick={() => void hub.act(api.allowScreen())}>
              {$t("computers.home.mac_screen")}
            </button>
          {/if}
          {#if !now.desktop.accessibility}
            <button class="btn btn-secondary btn-sm" onclick={() => void hub.act(api.allowInput())}>
              {$t("computers.home.mac_input")}
            </button>
          {/if}
        </div>
      </div>
    </div>
  {:else if wayland}
    <div class="notice notice-warning">
      <CIcon name="warning" />
      <div class="notice-body">
        <p class="notice-text">{$t("computers.says.wayland")}</p>
      </div>
    </div>
  {/if}
</section>

{#if chosen}
  <Trust {hub} pin={chosen.pin} bind:isOpen={trusting} />
  <Ask
    bind:isOpen={renaming}
    title={$t("computers.home.rename")}
    yes={$t("computers.save")}
    onyes={() => void hub.change(api.change(chosen!.pin, { name }))}
  >
    <input class="input" type="text" maxlength="64" aria-label={$t("computers.home.rename")} bind:value={name} />
  </Ask>
  <Ask
    bind:isOpen={forgetting}
    title={$t("computers.home.ask_forget", { name: chosen.name })}
    body={$t("computers.home.forget_hint")}
    yes={$t("computers.home.forget")}
    danger
    onyes={() => void hub.change(api.forget(chosen!.pin))}
  />
{/if}

<style>
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(290px, 1fr));
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .first {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding: var(--space-5);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
  }

  .first h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
    text-wrap: balance;
  }

  .first ol {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
    gap: var(--space-4);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .first li {
    display: flex;
    gap: var(--space-3);
    line-height: var(--leading-base);
    text-wrap: pretty;
  }

  .number {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    flex: none;
    border-radius: 50%;
    background: var(--accent-soft);
    color: var(--accent-hi);
    font-size: var(--text-sm);
    font-weight: 600;
  }

  .looking {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin: 0;
    color: var(--text-dim);
    font-size: var(--text-sm);
  }

  .address {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-3);
    color: var(--text-muted);
    font-size: var(--text-sm);
  }

  .address div {
    display: flex;
    gap: var(--space-2);
  }

  .address .input {
    width: 190px;
  }

  .me {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .me .group-label {
    margin: 0;
  }

  .address-list {
    font-variant-numeric: tabular-nums;
    user-select: text;
    -webkit-user-select: text;
  }

  .notice-text {
    margin: 0 0 var(--space-2);
  }
</style>
