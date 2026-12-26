<script lang="ts">
  import { t } from "$lib/i18n";
  import type { Line } from "$lib/computers/types";
  import CIcon from "../CIcon.svelte";

  let {
    lines,
    empty,
    say,
    autofocus = false,
  }: { lines: Line[]; empty: string; say: (text: string) => void; autofocus?: boolean } = $props();

  let text = $state("");
  let list = $state<HTMLOListElement>();

  $effect(() => {
    if (lines.length && list) list.scrollTop = list.scrollHeight;
  });

  function send(e: SubmitEvent) {
    e.preventDefault();
    if (!text.trim()) return;
    say(text);
    text = "";
  }

  function start(field: HTMLInputElement) {
    if (autofocus) field.focus();
  }
</script>

<div class="talk">
  {#if lines.length === 0}
    <p class="empty">{empty}</p>
  {:else}
    <ol bind:this={list} aria-live="polite">
      {#each lines as line, i (i)}
        <li class:mine={line.mine} dir="auto">{line.text}</li>
      {/each}
    </ol>
  {/if}
  <form onsubmit={send}>
    <input
      class="input"
      type="text"
      maxlength="2000"
      placeholder={$t("computers.session.write")}
      aria-label={$t("computers.session.write")}
      bind:value={text}
      use:start
    />
    <button class="btn btn-primary btn-icon" disabled={!text.trim()} aria-label={$t("computers.session.send")}>
      <CIcon name="send" />
    </button>
  </form>
</div>

<style>
  .talk {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-2);
    min-height: 0;
  }

  ol {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-1);
    min-height: 0;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  li {
    align-self: flex-start;
    max-width: 85%;
    padding: 6px 10px;
    border-radius: var(--radius-md);
    background: var(--fill-2);
    color: var(--text);
    font-size: var(--text-base);
    line-height: var(--leading-base);
    overflow-wrap: anywhere;
    white-space: pre-wrap;
    user-select: text;
    -webkit-user-select: text;
  }

  li.mine {
    align-self: flex-end;
    background: var(--accent-soft);
  }

  .empty {
    display: grid;
    flex: 1;
    place-items: center;
    margin: 0;
    padding: var(--space-4);
    color: var(--text-dim);
    font-size: var(--text-sm);
    text-align: center;
    text-wrap: balance;
  }

  form {
    display: flex;
    gap: var(--space-2);
  }

  .input {
    flex: 1;
    min-width: 0;
  }
</style>
