<script lang="ts">
  import { t } from "$lib/i18n";

  let {
    selectedQuality,
    selectedFormatId,
    audioOnly,
    onSelect,
    availableHeights = null,
    hasAudioOnly = false,
  }: {
    selectedQuality: string;
    selectedFormatId: string | null;
    audioOnly: boolean;
    onSelect: (quality: string) => void;
    availableHeights?: number[] | null;
    hasAudioOnly?: boolean;
  } = $props();

  const RESOLUTION_OPTIONS = [
    { value: "best", key: "omnibox.quality_best", height: Infinity },
    { value: "2160p", key: "omnibox.quality_2160p", height: 2160 },
    { value: "1440p", key: "omnibox.quality_1440p", height: 1440 },
    { value: "1080p", key: "omnibox.quality_1080p", height: 1080 },
    { value: "720p", key: "omnibox.quality_720p", height: 720 },
    { value: "480p", key: "omnibox.quality_480p", height: 480 },
    { value: "360p", key: "omnibox.quality_360p", height: 360 },
  ];

  let visibleOptions = $derived.by(() => {
    if (!availableHeights) return RESOLUTION_OPTIONS;
    return RESOLUTION_OPTIONS.filter(o => {
      if (o.height === Infinity) return true;
      return availableHeights!.some(h => h === o.height);
    });
  });

  function qualityLabel(value: string, key: string): string {
    const translated = $t(key);
    if (translated === key) return value;
    return translated;
  }
</script>

{#if !selectedFormatId}
  <div class="quality-group">
    <span class="quality-label">{$t('omnibox.quality')}</span>
    <div class="quality-pills">
      {#each visibleOptions as q (q.value)}
        <button
          class="quality-pill"
          class:active={!audioOnly && selectedQuality === q.value}
          aria-pressed={!audioOnly && selectedQuality === q.value}
          onclick={() => onSelect(q.value)}
        >
          {qualityLabel(q.value, q.key)}
        </button>
      {/each}
      {#if hasAudioOnly}
        <button
          class="quality-pill quality-pill--audio"
          class:active={audioOnly}
          aria-pressed={audioOnly}
          onclick={() => onSelect("audio")}
        >
          {$t('omnibox.quality_audio')}
        </button>
      {/if}
    </div>
    {#if availableHeights}
      <span class="quality-hint">{$t('omnibox.quality_from_formats')}</span>
    {/if}
  </div>
{/if}

<style>
  .quality-group {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .quality-label {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-dim);
  }

  .quality-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .quality-pill {
    height: 26px;
    padding: 0 var(--space-3);
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-muted);
    background: var(--fill-1);
    border: none;
    border-radius: var(--radius-full);
    cursor: pointer;
    white-space: nowrap;
    transition: background var(--duration-fast) var(--ease-out), color var(--duration-fast) var(--ease-out), box-shadow var(--duration-fast) var(--ease-out);
  }

  .quality-pill.active {
    background: var(--accent-soft);
    color: var(--accent-hi);
    box-shadow: inset 0 0 0 var(--hairline) color-mix(in srgb, var(--accent) 40%, transparent);
  }

  .quality-pill--audio {
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
    background: transparent;
  }

  .quality-pill--audio.active {
    background: var(--accent-soft);
  }

  @media (hover: hover) {
    .quality-pill:not(.active):hover {
      background: var(--fill-2);
      color: var(--text);
    }
  }

  .quality-pill:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .quality-hint {
    font-size: var(--text-xs);
    color: var(--text-dim);
  }
</style>
