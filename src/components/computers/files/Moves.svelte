<script lang="ts">
  import { t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import { say } from "$lib/computers/explain";
  import type { Transfer } from "$lib/computers/types";
  import { shownSize } from "$lib/computers/names";
  import CIcon from "../CIcon.svelte";

  let { moves, onclear }: { moves: Transfer[]; onclear: () => void } = $props();

  const percent = (m: Transfer) => (m.bytes > 0 ? Math.min(100, Math.floor((m.bytesDone / m.bytes) * 100)) : 0);
</script>

{#if moves.length > 0}
  <section class="moves" aria-label={$t("computers.files.moves")}>
    <header>
      <h2>{$t("computers.files.moves")}</h2>
      <button class="btn btn-ghost btn-sm" onclick={onclear}>{$t("computers.access.clear")}</button>
    </header>
    <ul>
      {#each moves as move (move.id)}
        <li>
          <CIcon name={move.receiving ? "download" : "upload"} />
          <span class="title" title={move.title}>{move.title}</span>
          {#if move.phase === "running"}
            <progress max="100" value={percent(move)} aria-label={move.title}></progress>
            <small>{shownSize(move.bytesDone)} / {shownSize(move.bytes)}</small>
            <button class="btn btn-ghost btn-sm btn-icon" aria-label={$t("computers.cancel")} onclick={() => void api.cancelTransfer(move.id)}>
              <CIcon name="close" />
            </button>
          {:else if move.phase === "failed"}
            <small class="bad">{say(move.error)}</small>
          {:else}
            <small>
              {$t(`computers.files.${move.phase}`)}{#if move.skipped > 0}&nbsp;· {$t("computers.files.skipped", { count: move.skipped })}{/if}
            </small>
            {#if move.phase === "done" && move.receiving && move.results[0]}
              <button
                class="btn btn-ghost btn-sm btn-icon"
                aria-label={$t("computers.show_in_folder")}
                onclick={() => void api.reveal(move.results[0]).catch(() => {})}><CIcon name="folder" /></button
              >
            {/if}
          {/if}
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .moves {
    flex: none;
    max-height: 170px;
    padding: var(--space-2) var(--space-3);
    overflow-y: auto;
    border-top: var(--hairline) solid var(--content-border);
  }

  header,
  li {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  header {
    justify-content: space-between;
  }

  h2 {
    margin: 0;
    color: var(--text-dim);
    font-size: var(--text-sm);
    font-weight: 600;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    min-height: 28px;
    font-size: var(--text-sm);
  }

  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  progress {
    width: 140px;
    accent-color: var(--accent);
  }

  small {
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
  }

  .bad {
    color: var(--danger);
  }
</style>
