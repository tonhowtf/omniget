<script lang="ts">
  import { formatBytes, type SegmentProgress } from "$lib/stores/download-store.svelte";
  import { t } from "$lib/i18n";

  let {
    segments,
    totalBytes,
    paused = false,
  }: {
    segments: SegmentProgress[];
    totalBytes: number | null;
    paused?: boolean;
  } = $props();

  let effectiveTotal = $derived.by(() => {
    if (totalBytes && totalBytes > 0) return totalBytes;
    let maxEnd = 0;
    for (const s of segments) {
      if (s.end > maxEnd) maxEnd = s.end;
    }
    return maxEnd > 0 ? maxEnd : 1;
  });

  function pct(value: number): number {
    return Math.max(0, Math.min(100, (value / effectiveTotal) * 100));
  }
</script>

<div
  class="seg-bar"
  dir="ltr"
  class:paused
  role="img"
  aria-label={$t("downloads.detail.segments_label", { count: segments.length }) as string}
>
  {#each segments as seg, idx (idx)}
    {@const segLen = Math.max(1, seg.end - seg.begin)}
    {@const filled = Math.max(0, Math.min(segLen, seg.downloaded))}
    {@const segPct = Math.round((filled / segLen) * 100)}
    <div
      class="seg-slot"
      style:left="{pct(seg.begin)}%"
      style:width="{Math.max(0.5, pct(segLen))}%"
      title={`#${idx + 1}: ${formatBytes(filled)} / ${formatBytes(segLen)} (${segPct}%)`}
    >
      <div class="seg-fill" style:width="{segPct}%"></div>
    </div>
  {/each}
</div>

<style>
  .seg-bar {
    position: relative;
    height: 6px;
    width: 100%;
    border-radius: var(--radius-full);
    background: var(--fill-2);
    overflow: hidden;
  }

  .seg-slot {
    position: absolute;
    top: 0;
    bottom: 0;
    box-shadow: inset 1px 0 0 var(--surface);
  }

  .seg-slot:first-child {
    box-shadow: none;
  }

  .seg-fill {
    height: 100%;
    background: var(--accent);
    transition: width 160ms var(--ease-out, ease-out);
  }

  .seg-bar.paused .seg-fill {
    background: var(--text-muted);
  }

  @media (prefers-reduced-motion: reduce) {
    .seg-fill {
      transition: none;
    }
  }

  :global([data-reduce-motion="true"]) .seg-fill {
    transition: none;
  }
</style>
