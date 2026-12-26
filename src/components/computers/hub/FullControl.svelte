<script lang="ts">
  import { untrack } from "svelte";
  import { locale, t } from "$lib/i18n";
  import type { Hub } from "$lib/computers/hub.svelte";
  import type { LinkState } from "$lib/computers/types";
  import Sheet from "../Sheet.svelte";

  let { hub, state: now }: { hub: Hub; state: LinkState } = $props();

  let choosing = $state(false);
  let working = $state(false);
  let chosen = $state.raw<string[]>([]);
  let full = $derived(now.fullControl);
  let known = $derived(now.computers.filter((c) => c.known));
  let names = $derived(known.filter((c) => full.viewers.includes(c.pin)).map((c) => c.name));

  $effect(() => {
    if (choosing) chosen = untrack(likely);
  });

  function likely(): string[] {
    const pins = known.map((c) => c.pin);
    const listed = pins.filter((pin) => full.viewers.includes(pin));
    if (listed.length > 0 || pins.length === 1) return listed.length > 0 ? listed : pins;
    return known.filter((c) => c.access === "always").map((c) => c.pin);
  }

  async function set(pins: string[] | null) {
    working = true;
    if (await hub.fullControl(pins, $locale)) choosing = false;
    working = false;
  }
</script>

<div class="group-row">
  <span class="group-row-content">
    <span class="group-row-title">{$t("computers.full.title")}</span>
    <span class="group-row-sub">
      {#if full.outdated}
        {$t("computers.full.old")}
      {:else if full.on}
        {$t("computers.full.on", { names: names.join(", ") })}
      {:else}
        {$t("computers.full.hint")}
      {/if}
    </span>
  </span>
  <span class="group-row-trailing">
    {#if full.on}
      <button class="btn btn-ghost btn-sm" disabled={working} onclick={() => void set(null)}>{$t("computers.access.remove")}</button>
      <button class="btn btn-secondary btn-sm" disabled={working} onclick={() => (choosing = true)}>
        {full.outdated ? $t("computers.full.update") : $t("computers.access.change")}
      </button>
    {:else}
      <button class="btn btn-secondary btn-sm" onclick={() => (choosing = true)}>{$t("computers.access.turn_on")}</button>
    {/if}
  </span>
</div>

<Sheet bind:isOpen={choosing} title={$t("computers.full.choose")} onsubmit={() => void set(chosen)}>
  <p class="dialog-body">{known.length > 0 ? $t("computers.full.body") : $t("computers.full.none")}</p>
  {#if known.length > 0}
    <div class="group">
      {#each known as computer (computer.pin)}
        <label class="group-row">
          <input type="checkbox" value={computer.pin} disabled={working} bind:group={chosen} />
          <span class="group-row-content">
            <span class="group-row-title"><bdi>{computer.name}</bdi></span>
            <span class="group-row-sub code"><bdi dir="ltr">{computer.code}</bdi></span>
          </span>
        </label>
      {/each}
    </div>
    <p class="check" role="status">
      {#if working}<span class="spinner" aria-hidden="true"></span>{/if}
      {working ? $t("computers.full.working") : $t("computers.full.check")}
    </p>
  {/if}
  {#snippet actions()}
    <button type="button" class="btn btn-secondary" disabled={working} onclick={() => (choosing = false)}>{$t("computers.cancel")}</button>
    <button class="btn btn-primary" disabled={working || chosen.length === 0}>
      {full.on ? $t("computers.save") : $t("computers.access.turn_on")}
    </button>
  {/snippet}
</Sheet>

<style>
  .dialog-body,
  .check {
    margin: 0;
    text-wrap: pretty;
  }

  .check {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--text-dim);
    font-size: var(--text-sm);
  }

  .code {
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.04em;
  }

  input {
    accent-color: var(--accent);
  }
</style>
