<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    subtitle?: string | null;
    count?: number | string | null;
    compact?: boolean;
    class?: string;
    leading?: Snippet;
    actions?: Snippet;
  }

  let {
    title,
    subtitle = null,
    count = null,
    compact = false,
    class: className = "",
    leading,
    actions,
  }: Props = $props();
</script>

<header class="canvas-header {className}" class:compact>
  <div class="canvas-header-main">
    {#if leading}
      <div class="canvas-header-leading">
        {@render leading()}
      </div>
    {/if}
    <div class="canvas-header-copy">
      <div class="canvas-header-title-row">
        <h1 class="canvas-header-title">{title}</h1>
        {#if count !== null && count !== undefined && count !== ""}
          <span class="canvas-header-count">{count}</span>
        {/if}
      </div>
      {#if subtitle}
        <p class="canvas-header-subtitle">{subtitle}</p>
      {/if}
    </div>
  </div>
  {#if actions}
    <div class="canvas-header-actions">
      {@render actions()}
    </div>
  {/if}
</header>

<style>
  .canvas-header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3) var(--space-4);
    padding-block: var(--space-4) var(--space-3);
    min-width: 0;
  }

  .canvas-header.compact {
    padding-block: var(--space-3) var(--space-2);
  }

  .canvas-header-main {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
    flex: 1 1 240px;
  }

  .canvas-header-leading {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .canvas-header-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .canvas-header-title-row {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    min-width: 0;
  }

  .canvas-header-title {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-xl);
    font-weight: var(--display-weight, 700);
    line-height: var(--leading-xl, 1.2);
    letter-spacing: var(--track-tight, -0.015em);
    color: var(--text);
    overflow-wrap: anywhere;
  }

  .canvas-header.compact .canvas-header-title {
    font-size: var(--text-lg);
    line-height: var(--leading-lg, 1.25);
  }

  .canvas-header-count {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 1px var(--space-2);
    border-radius: var(--radius-full);
    background: var(--fill-2);
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }

  .canvas-header-subtitle {
    margin: 0;
    color: var(--text-muted);
    font-family: var(--font-body);
    font-size: var(--text-sm);
    line-height: var(--leading-sm, 1.45);
    max-width: 68ch;
  }

  .canvas-header-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    margin-inline-start: auto;
    flex-shrink: 0;
  }
</style>
