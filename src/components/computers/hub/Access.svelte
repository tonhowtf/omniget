<script lang="ts">
  import { onMount } from "svelte";
  import { locale, t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import { explain } from "$lib/computers/explain";
  import type { Hub } from "$lib/computers/hub.svelte";
  import type { LinkState, Visit } from "$lib/computers/types";
  import { formatDuration } from "$lib/download-format";
  import { qrDataUrl } from "$lib/phone-app";
  import timeAgo from "$lib/time-ago";
  import Allowed from "../Allowed.svelte";
  import CIcon from "../CIcon.svelte";
  import FullControl from "./FullControl.svelte";
  import Trust from "./Trust.svelte";

  let { hub, state: now }: { hub: Hub; state: LinkState } = $props();

  const IDLE = [0, 5, 15, 30, 60];
  const SHOWN = 30;

  let open = $state<"password" | "code" | null>(null);
  let password = $state("");
  let visible = $state(false);
  let fresh = $state.raw<{ secret: string; picture: string } | null>(null);
  let code = $state("");
  let wrong = $state("");
  let visits = $state.raw<Visit[]>([]);
  let all = $state(false);
  let trusted = $state("");
  let trusting = $state(false);
  let named = $derived(now.computers.filter((c) => c.known && c.access !== "ask"));

  onMount(() => void read());

  async function read(clear = false) {
    visits = await api.history(clear).catch(() => []);
  }

  function show(what: "password" | "code") {
    open = open === what ? null : what;
    password = "";
    code = "";
    wrong = "";
    fresh = null;
    if (open === "code") void draw();
  }

  async function draw() {
    fresh = await api.newCode().catch((e) => ((wrong = explain(e)), null));
  }

  async function save(e: SubmitEvent, work: () => ReturnType<typeof api.state>) {
    e.preventDefault();
    wrong = "";
    try {
      const saved = work();
      await saved;
      await hub.change(saved);
      open = null;
    } catch (e) {
      wrong = explain(e);
    }
  }

  function rename(e: Event & { currentTarget: HTMLInputElement }) {
    void hub.change(api.setSettings({ name: e.currentTarget.value }));
  }

  function lasted(visit: Visit): string {
    return visit.endedMs ? formatDuration((visit.endedMs - visit.startedMs) / 1000) : ($t("computers.access.now") as string);
  }
</script>

<section aria-labelledby="alone-title">
  <h2 id="alone-title" class="group-label">{$t("computers.access.alone")}</h2>
  <div class="group">
    <div class="group-row">
      <span class="group-row-content" id="access-available">
        <span class="group-row-title">{$t("computers.home.available")}</span>
        <span class="group-row-sub">{$t("computers.home.available_hint")}</span>
      </span>
      <button
        class="toggle"
        role="switch"
        aria-checked={now.settings.available}
        aria-labelledby="access-available"
        onclick={() => void hub.change(api.setSettings({ available: !now.settings.available }))}
        ><span class="toggle-knob"></span></button
      >
    </div>
    <div class="group-row wrap">
      <span class="group-row-content">
        <span class="group-row-title">{$t("computers.access.password")}</span>
        <span class="group-row-sub">{$t("computers.access.password_hint")}</span>
      </span>
      <span class="group-row-trailing">
        {#if now.settings.hasPassword}
          <button class="btn btn-ghost btn-sm" onclick={() => void hub.change(api.setPassword(null))}>{$t("computers.access.remove")}</button>
        {/if}
        <button class="btn btn-secondary btn-sm" aria-expanded={open === "password"} onclick={() => show("password")}>
          {now.settings.hasPassword ? $t("computers.access.change") : $t("computers.access.choose")}
        </button>
      </span>
      {#if open === "password"}
        <form class="inside" onsubmit={(e) => void save(e, () => api.setPassword(password))}>
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="input"
            type={visible ? "text" : "password"}
            autocomplete="new-password"
            spellcheck="false"
            minlength="8"
            maxlength="128"
            placeholder={$t("computers.access.password_new")}
            aria-label={$t("computers.access.password_new")}
            autofocus
            bind:value={password}
          />
          <button type="button" class="btn btn-ghost btn-icon" aria-pressed={visible} aria-label={$t("computers.access.reveal")} onclick={() => (visible = !visible)}>
            <CIcon name={visible ? "hidden" : "eye"} />
          </button>
          <button class="btn btn-primary" disabled={password.length < 8}>{$t("computers.save")}</button>
          {#if wrong}<p class="field-error" role="alert">{wrong}</p>{/if}
        </form>
      {/if}
    </div>
    <div class="group-row wrap">
      <span class="group-row-content">
        <span class="group-row-title">{$t("computers.access.code")}</span>
        <span class="group-row-sub">{$t("computers.access.code_hint")}</span>
      </span>
      {#if now.settings.hasCode}
        <button class="btn btn-ghost btn-sm" onclick={() => void hub.change(api.setCode(null, null))}>{$t("computers.access.remove")}</button>
      {:else}
        <button class="btn btn-secondary btn-sm" aria-expanded={open === "code"} disabled={!now.settings.hasPassword} onclick={() => show("code")}>
          {$t("computers.access.turn_on")}
        </button>
      {/if}
      {#if open === "code" && !now.settings.hasCode}
        <form class="inside code" onsubmit={(e) => void save(e, () => api.setCode(fresh?.secret ?? null, code))}>
          {#if fresh}
            <img src={qrDataUrl(fresh.picture)} alt={$t("computers.access.code_picture")} width="168" height="168" />
            <div>
              <p>{$t("computers.access.code_scan")}</p>
              <code>{fresh.secret}</code>
              <div class="btn-row">
                <input
                  class="input"
                  type="text"
                  inputmode="numeric"
                  maxlength="6"
                  autocomplete="one-time-code"
                  placeholder="000000"
                  aria-label={$t("computers.access.code_type")}
                  bind:value={code}
                />
                <button class="btn btn-primary" disabled={code.trim().length !== 6}>{$t("computers.access.turn_on")}</button>
              </div>
            </div>
          {:else if !wrong}
            <span class="spinner" aria-hidden="true"></span>
          {/if}
          {#if wrong}<p class="field-error" role="alert">{wrong}</p>{/if}
        </form>
      {/if}
    </div>
    {#if now.fullControl.supported}<FullControl {hub} state={now} />{/if}
  </div>
</section>

<section aria-labelledby="during-title">
  <h2 id="during-title" class="group-label">{$t("computers.access.during")}</h2>
  <div class="group">
    <div class="group-row wrap">
      <span class="group-row-content">
        <span class="group-row-title">{$t("computers.access.usual")}</span>
        <span class="group-row-sub">{$t("computers.access.usual_hint")}</span>
      </span>
      <div class="inside">
        <Allowed value={now.settings.permissions} onchange={(permissions) => void hub.change(api.setSettings({ permissions }))} />
      </div>
    </div>
    <div class="group-row">
      <span class="group-row-content" id="access-lock"><span class="group-row-title">{$t("computers.access.lock")}</span></span>
      <button
        class="toggle"
        role="switch"
        aria-checked={now.settings.lockWhenDone}
        aria-labelledby="access-lock"
        onclick={() => void hub.change(api.setSettings({ lockWhenDone: !now.settings.lockWhenDone }))}
        ><span class="toggle-knob"></span></button
      >
    </div>
    <label class="group-row">
      <span class="group-row-content"><span class="group-row-title">{$t("computers.access.idle")}</span></span>
      <select
        class="select"
        value={now.settings.idleMinutes}
        onchange={(e) => void hub.change(api.setSettings({ idleMinutes: Number(e.currentTarget.value) }))}
      >
        {#each [...new Set([...IDLE, now.settings.idleMinutes])].sort((a, b) => a - b) as minutes (minutes)}
          <option value={minutes}>{minutes === 0 ? $t("computers.access.never") : $t("computers.access.minutes", { count: minutes })}</option>
        {/each}
      </select>
    </label>
    <label class="group-row">
      <span class="group-row-content"><span class="group-row-title">{$t("computers.access.name")}</span></span>
      <input class="input" type="text" maxlength="64" value={now.settings.name ?? now.me.name} onchange={rename} />
    </label>
    <div class="group-row">
      <span class="group-row-content">
        <span class="group-row-title">{$t("computers.full.code")}</span>
        <span class="group-row-sub">{$t("computers.full.code_hint")}</span>
      </span>
      <code dir="ltr">{now.fullControl.code}</code>
    </div>
  </div>
</section>

{#if named.length > 0}
  <section aria-labelledby="named-title">
    <h2 id="named-title" class="group-label">{$t("computers.access.named")}</h2>
    <ul class="group">
      {#each named as computer (computer.pin)}
        <li class="group-row">
          <span class="group-row-content"><span class="group-row-title">{computer.name}</span></span>
          <span class="tag" class:tag-success={computer.access === "always"} class:tag-danger={computer.access === "never"}>
            {$t(`computers.trust.${computer.access}`)}
          </span>
          <button class="btn btn-secondary btn-sm" onclick={() => ((trusted = computer.pin), (trusting = true))}>{$t("computers.access.change")}</button>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<section aria-labelledby="past-title">
  <header>
    <h2 id="past-title" class="group-label">{$t("computers.access.history")}</h2>
    {#if visits.length > 0}
      <button class="btn btn-ghost btn-sm" onclick={() => void read(true)}>{$t("computers.access.clear")}</button>
    {/if}
  </header>
  {#if visits.length === 0}
    <p class="none">{$t("computers.access.no_history")}</p>
  {:else}
    <ul class="group">
      {#each all ? visits : visits.slice(0, SHOWN) as visit, i (i)}
        <li class="group-row">
          <CIcon name={visit.incoming ? "download" : "right"} />
          <span class="group-row-content">
            <span class="group-row-title">
              {$t(visit.incoming ? "computers.access.came" : "computers.access.went", { name: visit.name })}
            </span>
          </span>
          <span class="when">{timeAgo(visit.startedMs, $locale)} · {lasted(visit)}</span>
        </li>
      {/each}
    </ul>
    {#if !all && visits.length > SHOWN}
      <button class="btn btn-ghost btn-sm" onclick={() => (all = true)}>{$t("computers.access.all")}</button>
    {/if}
  {/if}
</section>

<div class="stop">
  <button class="btn btn-secondary" onclick={() => void hub.act(api.halt(!now.halted)).then(() => hub.refresh())}>
    <CIcon name={now.halted ? "check" : "shield"} />{now.halted ? $t("computers.access.resume") : $t("computers.guests.pause")}
  </button>
</div>

{#if trusted}<Trust {hub} pin={trusted} bind:isOpen={trusting} />{/if}

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  section header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .group-label {
    margin: 0;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .wrap {
    flex-wrap: wrap;
  }

  .inside {
    display: flex;
    flex-basis: 100%;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .inside > :global(.allowed) {
    width: 100%;
  }

  .inside > .input {
    flex: 1;
    max-width: 320px;
  }

  .field-error {
    flex-basis: 100%;
    margin: 0;
  }

  .code {
    align-items: flex-start;
    gap: var(--space-4);
  }

  .code img {
    padding: 8px;
    border-radius: var(--radius-md);
    background: #fff;
  }

  .code div {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 220px;
  }

  .code .btn-row {
    flex: none;
    flex-direction: row;
  }

  .code .input {
    width: 110px;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.12em;
  }

  .code p {
    margin: 0;
    font-size: var(--text-sm);
    text-wrap: pretty;
  }

  code {
    font-size: var(--text-sm);
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }

  label.group-row .input {
    width: 220px;
  }

  .when {
    color: var(--text-dim);
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .none {
    margin: 0;
    padding: 0 var(--space-2);
    color: var(--text-dim);
    font-size: var(--text-sm);
  }

  .stop {
    display: flex;
  }
</style>
