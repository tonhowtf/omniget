<script lang="ts">
  import type { Snippet } from "svelte";
  import { t } from "$lib/i18n";
  import Sheet from "./Sheet.svelte";

  let {
    isOpen = $bindable(false),
    title,
    body = "",
    yes,
    danger = false,
    onyes,
    children,
  }: {
    isOpen?: boolean;
    title: string;
    body?: string;
    yes: string;
    danger?: boolean;
    onyes: () => void;
    children?: Snippet;
  } = $props();

  function agree() {
    isOpen = false;
    onyes();
  }
</script>

<Sheet bind:isOpen {title} onsubmit={agree}>
  {#if body}<p class="dialog-body">{body}</p>{/if}
  {@render children?.()}
  {#snippet actions()}
    <button type="button" class="btn btn-secondary" onclick={() => (isOpen = false)}>{$t("computers.cancel")}</button>
    <button class="btn" class:btn-destructive={danger} class:btn-primary={!danger}>{yes}</button>
  {/snippet}
</Sheet>

<style>
  .dialog-body {
    margin: 0;
    text-wrap: pretty;
  }
</style>
