<script lang="ts">
  import { open as openUrl } from "@tauri-apps/plugin-shell";
  import { t } from "$lib/i18n";
  import type { CanvasNode } from "$lib/canvas/model/types";
  import { useEngine } from "$lib/canvas/engine.svelte";
  import { openLinkInPortal } from "$lib/canvas/menu/model";

  let { node }: { node: CanvasNode } = $props();
  const engine = useEngine();

  const url = $derived(String(node.data.url ?? ""));
  const host = $derived.by(() => {
    try {
      return new URL(url).host;
    } catch {
      return url;
    }
  });

  function open(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    if (e.shiftKey && url) {
      openLinkInPortal(engine, node.id);
      return;
    }
    if (/^https?:\/\//i.test(url)) void openUrl(url).catch(() => {});
  }

  function onUrlKey(e: KeyboardEvent) {
    if (e.shiftKey && e.key === "Enter" && url) {
      e.preventDefault();
      e.stopPropagation();
      openLinkInPortal(engine, node.id);
    }
  }

  function dblOpenPortal(el: HTMLElement) {
    const handler = (e: MouseEvent) => {
      if (!e.shiftKey || !url) return;
      e.preventDefault();
      e.stopPropagation();
      openLinkInPortal(engine, node.id);
    };
    el.addEventListener("dblclick", handler);
    return { destroy: () => el.removeEventListener("dblclick", handler) };
  }
</script>

<div class="link" use:dblOpenPortal>
  <div class="title">{node.title || host || $t("canvas.engine.linkEmpty", { default: "Link" })}</div>
  {#if url}
    <button type="button" class="url" onclick={open} onkeydown={onUrlKey} title={url}>{host}</button>
  {/if}
</div>

<style>
  .link {
    height: 100%;
    padding: 8px 12px;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 2px;
    min-width: 0;
    overflow: hidden;
    color: var(--text);
  }
  .title {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .url {
    all: unset;
    display: block;
    max-width: 100%;
    cursor: pointer;
    color: var(--accent-text, var(--accent));
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .url:hover {
    text-decoration: underline;
  }
</style>
