<script lang="ts">
  import { onMount, tick } from "svelte";
  import { t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import { describe, HelperTalk, wanted } from "$lib/computers/helper.svelte";
  import type { Helper } from "$lib/computers/types";
  import Markdown from "#components/central/threads/Markdown.svelte";
  import CIcon from "../CIcon.svelte";

  let { talk, commands }: { talk: HelperTalk; commands: boolean } = $props();

  const CHOSEN = "omniget.computers.helper";

  let helpers = $state.raw<Helper[] | null>(null);
  let chosen = $state("");
  let careful = $state(false);
  let text = $state("");
  let list = $state<HTMLDivElement>();
  let field = $state<HTMLTextAreaElement>();
  let ended = $derived({ failed: $t("transfer.failed"), stopped: $t("computers.files.cancelled") });
  let ideas = $derived(
    ["check", "install", "fix"].map((id) => $t(`computers.ai.idea_${id}`)),
  );

  onMount(async () => {
    helpers = await api.helpers().catch(() => []);
    const before = localStorage.getItem(CHOSEN);
    chosen = (helpers.find((h) => h.id === before) ?? helpers[0])?.id ?? "";
    await tick();
    field?.focus();
  });

  $effect(() => {
    if (talk.entries.length && list) list.scrollTop = list.scrollHeight;
  });

  function pick(e: Event & { currentTarget: HTMLSelectElement }) {
    chosen = e.currentTarget.value;
    localStorage.setItem(CHOSEN, chosen);
  }

  function send() {
    if (!text.trim() || !chosen || talk.busy) return;
    void talk.ask(chosen, text, careful);
    text = "";
  }

  function key(e: KeyboardEvent) {
    if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
    e.preventDefault();
    send();
  }
</script>

{#if helpers && helpers.length === 0}
  <div class="empty">
    <CIcon name="spark" size={26} />
    <strong>{$t("computers.ai.none")}</strong>
    <p>{$t("computers.ai.none_hint")}</p>
  </div>
{:else}
  <div class="top">
    <select class="select" aria-label={$t("computers.ai.which")} value={chosen} onchange={pick} disabled={talk.busy}>
      {#each helpers ?? [] as helper (helper.id)}
        <option value={helper.id}>{helper.name}</option>
      {/each}
    </select>
    <button
      class="btn btn-ghost btn-sm"
      disabled={talk.busy || talk.entries.length === 0}
      onclick={() => talk.clear()}>{$t("computers.ai.new")}</button
    >
  </div>
  <div class="list" bind:this={list} aria-live="polite">
    {#if talk.entries.length === 0}
      <div class="empty">
        <p>{$t("computers.ai.hint", { name: talk.name })}</p>
        <ul>
          {#each ideas as idea (idea)}
            <li><button class="btn btn-secondary" onclick={() => { text = idea; field?.focus(); }}>{idea}</button></li>
          {/each}
        </ul>
      </div>
    {/if}
    {#each talk.entries as entry, i (i)}
      {#if entry.kind === "mine"}
        <p class="mine" dir="auto">{entry.text}</p>
      {:else if entry.kind === "said"}
        <div class="said" dir="auto"><Markdown text={entry.text} streaming={talk.busy && i === talk.entries.length - 1} /></div>
      {:else if entry.kind === "error"}
        <p class="notice notice-danger" role="alert">{entry.text}</p>
      {:else if entry.kind === "step"}
        {@const step = describe(entry.tool, entry.input, talk.name)}
        <details class="step" class:failed={entry.state === "failed"}>
          <summary>
            {#if entry.state === "running"}<span class="spinner spinner-sm" aria-hidden="true"></span>
            {:else}<CIcon name={entry.state === "done" ? "check" : "warning"} size={14} />{/if}
            <span>{$t(step.key, step.values)}{#if entry.state === "failed" || entry.state === "stopped"}{` · ${ended[entry.state]}`}{/if}</span>
          </summary>
          {#if step.detail}<pre dir="ltr">{step.detail}</pre>{/if}
          {#if entry.output}<pre class="output" dir="ltr">{entry.output}</pre>{/if}
        </details>
      {:else if entry.kind === "ask" && entry.open}
        {@const want = wanted(entry.tool, entry.preview, talk.name)}
        <div class="ask" role="alertdialog" aria-label={$t("computers.ai.may_i")}>
          <strong>{$t("computers.ai.may_i")}</strong>
          {#if want}<span>{$t(want.key, want.values)}</span>{/if}
          <pre dir="ltr">{want ? want.detail : `${entry.tool}\n${entry.preview}`}</pre>
          <div class="btn-row end">
            <button class="btn btn-secondary btn-sm" onclick={() => void talk.answer(entry.id, false)}>
              {$t("computers.refuse")}
            </button>
            <button class="btn btn-primary btn-sm" onclick={() => void talk.answer(entry.id, true)}>
              {$t("computers.allow")}
            </button>
          </div>
        </div>
      {/if}
    {/each}
  </div>
  {#if !commands}<p class="notice notice-warning">{$t("computers.ai.no_commands", { name: talk.name })}</p>{/if}
  <div class="write">
    <textarea
      class="input"
      rows="2"
      maxlength="8000"
      placeholder={$t("computers.ai.placeholder", { name: talk.name })}
      aria-label={$t("computers.ai.placeholder", { name: talk.name })}
      bind:this={field}
      bind:value={text}
      onkeydown={key}
    ></textarea>
    {#if talk.busy}
      <button class="btn btn-destructive" onclick={() => talk.stop()}><CIcon name="stop" fill />{$t("computers.ai.stop")}</button>
    {:else}
      <button class="btn btn-primary" disabled={!text.trim() || !chosen} onclick={send}>{$t("computers.ai.send")}</button>
    {/if}
  </div>
  <label class="careful">
    <input type="checkbox" class="checkbox" bind:checked={careful} disabled={talk.busy} />
    {$t("computers.ai.careful")}
  </label>
{/if}

<style>
  .top {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .select {
    flex: 1;
    min-width: 0;
  }

  .list {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-2);
    min-height: 0;
    overflow-y: auto;
    font-size: var(--text-base);
    line-height: var(--leading-base);
  }

  .list p,
  .said {
    margin: 0;
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }

  .mine {
    align-self: flex-end;
    max-width: 88%;
    padding: 6px 10px;
    border-radius: var(--radius-md);
    background: var(--accent-soft);
    white-space: pre-wrap;
  }

  .step summary {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 2px 0;
    color: var(--text-muted);
    font-size: var(--text-sm);
    cursor: pointer;
    list-style: none;
  }

  .step summary::-webkit-details-marker {
    display: none;
  }

  .step summary:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
    border-radius: var(--radius-sm);
  }

  .step.failed summary {
    color: var(--danger);
  }

  pre {
    max-height: 180px;
    margin: var(--space-1) 0 0;
    padding: var(--space-2);
    overflow: auto;
    border-radius: var(--radius-sm);
    background: var(--fill-1);
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }

  .output {
    color: var(--text-muted);
  }

  .ask {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    border: var(--hairline) solid var(--content-border);
    border-radius: var(--radius-md);
    background: var(--fill-1);
  }

  .write {
    display: flex;
    align-items: flex-end;
    gap: var(--space-2);
  }

  .write textarea {
    flex: 1;
    min-width: 0;
    height: auto;
    padding: 7px 10px;
    resize: none;
    line-height: var(--leading-base);
  }

  .careful {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--text-muted);
    font-size: var(--text-sm);
  }

  .notice {
    margin: 0;
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    font-size: var(--text-sm);
  }

  .empty {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    padding: var(--space-3);
    color: var(--text-muted);
    font-size: var(--text-sm);
    text-align: center;
    text-wrap: balance;
  }

  .empty p {
    margin: 0;
  }

  .empty ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    width: 100%;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .empty .btn {
    justify-content: flex-start;
    width: 100%;
    height: auto;
    padding: 7px var(--space-3);
    font-size: var(--text-sm);
    font-weight: 400;
    line-height: var(--leading-sm);
    text-align: start;
    text-wrap: pretty;
    white-space: normal;
  }
</style>
