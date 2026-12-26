<script lang="ts">
  import type { Snippet } from "svelte";
  import DialogContainer from "#components/dialog/DialogContainer.svelte";

  let {
    isOpen = $bindable(false),
    title,
    onclose,
    onsubmit,
    children,
    actions,
  }: {
    isOpen?: boolean;
    title: string;
    onclose?: () => void;
    onsubmit?: () => void;
    children?: Snippet;
    actions: Snippet;
  } = $props();

  const id = $props.id();

  function submit(e: Event) {
    e.preventDefault();
    onsubmit?.();
  }
</script>

<DialogContainer bind:isOpen titleId={id} onClose={onclose}>
  <svelte:element this={onsubmit ? "form" : "div"} class="sheet" onsubmit={submit}>
    <h2 {id} class="dialog-title">{title}</h2>
    {@render children?.()}
    <div class="dialog-actions">{@render actions()}</div>
  </svelte:element>
</DialogContainer>

<style>
  .sheet {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-5) var(--space-5) 0;
  }

  .dialog-title {
    overflow-wrap: anywhere;
  }

  .dialog-actions {
    position: sticky;
    bottom: 0;
    z-index: 1;
    flex-wrap: wrap;
    margin: 0 calc(-1 * var(--space-5));
    padding: var(--space-3) var(--space-5) var(--space-5);
    background: var(--popup-bg);
  }
</style>
