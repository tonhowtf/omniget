<script lang="ts">
  import { tick } from "svelte";
  import { t } from "$lib/i18n";
  import { useEngine } from "$lib/canvas/engine.svelte";
  import type { Group } from "$lib/canvas/model/types";
  import { atWorld } from "$lib/canvas/screen";

  let { group }: { group: Group } = $props();
  const engine = useEngine();
  let editing = $state(false);
  let draft = $state("");
  let trigger = $state<HTMLButtonElement>();
  let input = $state<HTMLInputElement>();
  const name = $derived(group.name || $t("canvas.sidebar.group", { default: "Group" }));
  const renameLabel = $derived(`${$t("canvas.engine.rename", { default: "Rename" })} ${name}`);

  const bounds = $derived.by(() => {
    void engine.store.version;
    return engine.groupBounds(group.id);
  });

  function down(e: PointerEvent) {
    if (e.button !== 0 || editing) return;
    e.stopPropagation();
    e.preventDefault();
    engine.tools.startGroupDrag(e, group.id);
    // Keep double-clicks on the header. Drag events still bubble to the canvas.
    if (e.isTrusted) trigger?.setPointerCapture(e.pointerId);
  }

  async function startRename() {
    draft = group.name ?? "";
    editing = true;
    await tick();
    input?.focus({ preventScroll: true });
    input?.select();
  }

  function finishRename(save: boolean, restoreFocus: boolean) {
    if (!editing) return;
    editing = false;
    const next = draft.trim();
    if (save && next && next !== group.name) engine.renameGroup(group.id, next);
    if (restoreFocus) void tick().then(() => trigger?.focus({ preventScroll: true }));
  }
</script>

{#if bounds}
  <div
    class="pos"
    style:transform={atWorld(bounds.x, bounds.y, 0, -26)}
    style:--gc={group.color ?? "#7c8cff"}
    data-canvas-chrome
    data-canvas-keys="own"
  >
    {#if editing}
      <div class="header">
        <span class="swatch"></span>
        <input
          bind:this={input}
          bind:value={draft}
          aria-label={renameLabel}
          onblur={() => finishRename(true, false)}
          onkeydown={(e) => {
            e.stopPropagation();
            if (e.isComposing || (e.key !== "Enter" && e.key !== "Escape")) return;
            e.preventDefault();
            finishRename(e.key === "Enter", true);
          }}
        />
      </div>
    {:else}
      <button
        bind:this={trigger}
        type="button"
        class="header"
        aria-label={renameLabel}
        aria-keyshortcuts="F2"
        onpointerdown={down}
        onclick={(e) => { if (e.detail === 0) void startRename(); }}
        ondblclick={() => void startRename()}
        onkeydown={(e) => {
          if (e.key !== "F2") return;
          e.preventDefault();
          void startRename();
        }}
      >
        <span class="swatch"></span>
        <span class="name">{name}</span>
      </button>
    {/if}
  </div>
{/if}

<style>
  .pos {
    position: absolute;
    left: 0;
    top: 0;
    pointer-events: none;
  }
  .header {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 22px;
    padding: 0 8px;
    border-radius: 6px;
    font-family: inherit;
    font-size: 11px;
    font-weight: 600;
    color: var(--text);
    background: color-mix(in srgb, var(--gc) 18%, var(--popup-bg, #222));
    border: 1px solid color-mix(in srgb, var(--gc) 55%, transparent);
    pointer-events: auto;
    cursor: grab;
    user-select: none;
    white-space: nowrap;
  }
  button.header:focus-visible,
  div.header:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .swatch {
    width: 8px;
    height: 8px;
    border-radius: 2px;
    background: var(--gc);
  }
  input {
    width: 120px;
    font: inherit;
    border: none;
    outline: none;
    background: transparent;
    color: inherit;
  }
</style>
