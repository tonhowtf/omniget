<script lang="ts">
  import { t } from "$lib/i18n";
  import { radioKeydown } from "$lib/radio-group";
  import { migrateLegacyPreset, type CuratedDesign } from "$lib/stores/settings-store.svelte";
  import { CURATED_DESIGN_ITEMS } from "../settings-helpers";

  interface Props {
    value: string;
    mode: "light" | "dark";
    onchange: (next: CuratedDesign) => Promise<boolean> | boolean;
  }

  let { value, mode, onchange }: Props = $props();
  const designs = CURATED_DESIGN_ITEMS.map((item) => item.id);

  let activeDesign = $derived<CuratedDesign>(migrateLegacyPreset(value).design);

  async function pick(id: CuratedDesign) {
    if (id === activeDesign) return;
    await onchange(id);
  }
</script>

<div class="design-grid" role="radiogroup" aria-label={$t("settings.appearance.designs.gallery_title") as string}>
  {#each CURATED_DESIGN_ITEMS as item (item.id)}
    {@const selected = activeDesign === item.id}
    <button
      type="button"
      class="design-card"
      class:selected
      role="radio"
      aria-checked={selected}
      tabindex={selected ? 0 : -1}
      onkeydown={(e) => radioKeydown(e, designs, item.id, pick)}
      onclick={() => pick(item.id)}
    >
      <div class="design-preview" data-design={item.id} data-theme={mode} aria-hidden="true">
        <div class="mini-rail">
          <span class="mini-dot"></span>
          <span class="mini-nav active"></span>
          <span class="mini-nav"></span>
          <span class="mini-nav short"></span>
        </div>
        <div class="mini-canvas">
          <div class="mini-head">
            <span class="mini-type">{$t("settings.appearance.designs.preview_sample")}</span>
            <span class="mini-pill"></span>
          </div>
          <div class="mini-lines">
            <span class="mini-line wide"></span>
            <span class="mini-line"></span>
          </div>
          <div class="mini-chips">
            <span class="mini-chip"></span>
            <span class="mini-chip muted"></span>
          </div>
        </div>
      </div>
      <div class="design-meta">
        <span class="design-name-row">
          <span class="design-name">{$t(`settings.appearance.designs.${item.i18nKey}.name`)}</span>
          {#if selected}
            <span class="design-check" aria-hidden="true">
              <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
                <path d="M3.2 8.4l3 3 6.6-6.8" />
              </svg>
            </span>
          {/if}
        </span>
        <span class="design-desc">{$t(`settings.appearance.designs.${item.i18nKey}.desc`)}</span>
      </div>
    </button>
  {/each}
</div>

<style>
  .design-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(196px, 1fr));
    gap: var(--space-3);
  }

  .design-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-2);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: inset 0 0 0 var(--border-w, 1px) var(--content-border);
    text-align: start;
    cursor: pointer;
    transition:
      box-shadow var(--duration-fast) var(--ease-out),
      background var(--duration-fast) var(--ease-out),
      transform var(--duration-fast) var(--ease-out);
  }

  @media (hover: hover) {
    .design-card:hover {
      background: var(--surface-hi);
      box-shadow: inset 0 0 0 var(--border-w, 1px) var(--border-hi);
    }
  }

  .design-card:active {
    transform: scale(var(--btn-press-scale, 0.985));
  }

  .design-card.selected {
    box-shadow: inset 0 0 0 2px var(--accent);
    background: color-mix(in srgb, var(--accent) 6%, var(--surface));
  }

  .design-card:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .design-preview {
    display: grid;
    grid-template-columns: 38px 1fr;
    gap: 5px;
    height: 86px;
    padding: 6px;
    border-radius: calc(var(--pane-radius, 12px) * 0.65);
    background: var(--shell-bg, var(--primary));
    color: var(--secondary);
    box-shadow: inset 0 0 0 var(--border-w, 1px) var(--content-border);
    overflow: hidden;
  }

  .mini-rail {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 3px 2px;
  }

  .mini-dot {
    width: 10px;
    height: 10px;
    border-radius: var(--radius-full);
    background: var(--accent);
    margin-block-end: 2px;
  }

  .mini-nav {
    display: block;
    height: 6px;
    width: 100%;
    border-radius: var(--radius-xs);
    background: color-mix(in srgb, var(--secondary) 16%, transparent);
  }

  .mini-nav.short {
    width: 70%;
  }

  .mini-nav.active {
    background: var(--nav-active-bg, var(--surface-hi-src));
    box-shadow: var(--nav-active-shadow, none);
  }

  .mini-canvas {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    padding: 7px 8px;
    border-radius: calc(var(--pane-radius, 12px) * 0.55);
    background: var(--pane);
    box-shadow: var(--elev-pane, inset 0 0 0 var(--border-w, 1px) var(--content-border));
  }

  .mini-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .mini-type {
    font-family: var(--font-display);
    font-size: 15px;
    font-weight: var(--display-weight, 700);
    line-height: 1;
    letter-spacing: var(--track-tight, -0.02em);
    color: var(--secondary);
  }

  .mini-pill {
    width: 24px;
    height: 9px;
    border-radius: var(--btn-radius, 6px);
    background: var(--cta, var(--accent));
  }

  .mini-lines {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .mini-line {
    height: 4px;
    width: 68%;
    border-radius: var(--radius-full);
    background: color-mix(in srgb, var(--tertiary) 45%, transparent);
  }

  .mini-line.wide {
    width: 92%;
    background: color-mix(in srgb, var(--secondary) 28%, transparent);
  }

  .mini-chips {
    display: flex;
    gap: 4px;
  }

  .mini-chip {
    height: 8px;
    width: 28px;
    border-radius: var(--radius-sm);
    background: var(--surface-src);
    box-shadow: inset 0 0 0 var(--border-w, 1px) var(--content-border);
  }

  .mini-chip.muted {
    width: 20px;
    background: color-mix(in srgb, var(--accent) 22%, var(--surface-src));
  }

  .design-meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 0 var(--space-1) var(--space-1);
  }

  .design-name-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .design-name {
    font-family: var(--font-body);
    font-size: var(--text-base);
    font-weight: 600;
    color: var(--text);
  }

  .design-check {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border-radius: var(--radius-full);
    background: var(--accent);
    color: var(--on-accent);
    flex-shrink: 0;
  }

  .design-desc {
    font-size: var(--text-xs);
    line-height: var(--leading-xs);
    color: var(--text-muted);
  }
</style>
