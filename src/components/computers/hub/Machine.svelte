<script lang="ts">
  import { locale, t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import type { Hub } from "$lib/computers/hub.svelte";
  import { systemIcon, systemName } from "$lib/computers/names";
  import { VIEW, type Computer, type To } from "$lib/computers/types";
  import timeAgo from "$lib/time-ago";
  import Popup from "#components/tube/cards/Popup.svelte";
  import CIcon, { type CIconName } from "../CIcon.svelte";

  let {
    hub,
    computer,
    ontrust,
    onrename,
    onforget,
  }: {
    hub: Hub;
    computer: Computer;
    ontrust: () => void;
    onrename: () => void;
    onforget: () => void;
  } = $props();

  let menu = $state(false);
  let waking = $state(false);
  let more = $state<HTMLButtonElement>();
  let to = $derived<To>({ kind: "known", value: computer.pin });
  let seen = $derived(computer.lastSessionMs ?? computer.lastSeenMs);

  function pick(work: () => unknown) {
    menu = false;
    void work();
  }

  async function wake() {
    waking = true;
    await hub.act(api.wake(computer.pin), $t("computers.home.waking", { name: computer.name }));
    setTimeout(() => (waking = false), 20_000);
  }
</script>

{#snippet item(icon: CIconName, label: string, work: () => unknown, danger = false)}
  <button class="menu-item" class:destructive={danger} role="menuitem" onclick={() => pick(work)}>
    <CIcon name={icon} />{label}
  </button>
{/snippet}

<li class="machine" class:away={!computer.online}>
  <div class="top">
    <span class="face"><CIcon name={systemIcon(computer.os)} size={22} /></span>
    <div class="who">
      <h3 title={computer.name}>
        <span class="name" dir="auto">{computer.name}</span>
        {#if computer.favorite}<span class="star"><CIcon name="star" size={13} fill /></span>{/if}
      </h3>
      <p>{[systemName(computer.os), computer.address].filter(Boolean).join(" · ")}</p>
    </div>
    <button
      class="btn btn-ghost btn-sm btn-icon"
      bind:this={more}
      aria-haspopup="menu"
      aria-expanded={menu}
      aria-label={$t("computers.home.more", { name: computer.name })}
      onclick={() => (menu = !menu)}><CIcon name="more" /></button
    >
  </div>
  <p class="state">
    <span class="dot" class:on={computer.online} aria-hidden="true"></span>
    {#if computer.online}
      {$t("computers.home.online")}
    {:else if waking}
      {$t("computers.home.waking", { name: computer.name })}
    {:else}
      {$t("computers.home.offline")}{#if seen}&nbsp;· {timeAgo(seen, $locale)}{/if}
    {/if}
  </p>
  <div class="go">
    {#if !computer.online && computer.canWake}
      <button class="btn btn-primary" disabled={waking} onclick={() => void wake()}>
        <CIcon name="wake" />{$t("computers.home.wake")}
      </button>
      <button class="btn btn-secondary" onclick={() => void hub.connect(to)}>{$t("computers.home.control")}</button>
    {:else}
      <button class="btn btn-primary" onclick={() => void hub.connect(to)}>
        <CIcon name="pointer" />{$t("computers.home.control")}
      </button>
      {#if computer.known}
        <button class="btn btn-secondary" onclick={() => void hub.act(api.openFiles(computer.pin))}>
          <CIcon name="folder" />{$t("computers.home.files")}
        </button>
      {/if}
    {/if}
  </div>
</li>

{#if menu && more}
  <Popup anchor={more} class="popover" label={computer.name} onclose={() => (menu = false)}>
    {@render item("eye", $t("computers.home.watch"), () => hub.connect(to, VIEW))}
    {@render item("monitor", $t("computers.home.show_mine"), () =>
      hub.act(api.offer(computer.pin), $t("computers.home.shown", { name: computer.name })),
    )}
    {#if computer.canWake && computer.online === false}{@render item("wake", $t("computers.home.wake"), wake)}{/if}
    {#if computer.known}
      <div class="menu-separator" role="separator"></div>
      {@render item("shield", $t("computers.home.trust"), ontrust)}
      {@render item("star", computer.favorite ? $t("computers.home.unstar") : $t("computers.home.star"), () =>
        hub.change(api.change(computer.pin, { favorite: !computer.favorite })),
      )}
      {@render item("pen", $t("computers.home.rename"), onrename)}
      <div class="menu-separator" role="separator"></div>
      {@render item("trash", $t("computers.home.forget"), onforget, true)}
    {/if}
  </Popup>
{/if}

<style>
  .machine {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-width: 0;
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
  }

  .top {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .face {
    display: grid;
    place-items: center;
    width: 42px;
    height: 42px;
    flex: none;
    border-radius: var(--radius-md);
    background: var(--accent-soft);
    color: var(--accent-hi);
  }

  .away .face {
    background: var(--fill-1);
    color: var(--text-dim);
  }

  .who {
    flex: 1;
    min-width: 0;
  }

  h3 {
    display: flex;
    align-items: center;
    gap: 5px;
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .star {
    flex: none;
    color: var(--warning);
  }

  p {
    margin: 0;
    overflow: hidden;
    color: var(--text-dim);
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .state {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .dot {
    width: 8px;
    height: 8px;
    flex: none;
    border-radius: 50%;
    background: var(--fill-3);
  }

  .dot.on {
    background: var(--success);
  }

  .go {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .go .btn {
    flex: 1 1 auto;
  }
</style>
