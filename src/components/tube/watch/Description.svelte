<script lang="ts">
  import { t } from "$lib/i18n";
  import { fmtCount } from "$lib/tube/format";
  import { tubePrefs } from "$lib/tube/prefs.svelte";
  import type { WatchInfo } from "$lib/tube/types";
  import Runs from "./Runs.svelte";

  let { info, onseek }: { info: WatchInfo; onseek: (t: number) => void } = $props();

  let open = $state(false);
  let body = $state<HTMLDivElement>();
  let overflows = $state(true);

  $effect(() => {
    void info.id;
    open = false;
  });

  $effect(() => {
    void info.description;
    if (!body || open) return;
    overflows = body.scrollHeight > body.clientHeight + 2;
  });

  let views = $derived(
    tubePrefs().hide_metrics
      ? ""
      : open && info.views != null
        ? ($t("tube.card.views", { count: info.views.toLocaleString() }) as string)
        : info.views_text || (info.views != null ? ($t("tube.card.views", { count: fmtCount(info.views) }) as string) : ""),
  );
  let when = $derived(open ? info.date_text || info.published_text : info.published_text || info.date_text);
  let tags = $derived(info.description.filter((r) => r.text.startsWith("#") && r.url).slice(0, 3));
  let hasText = $derived(info.description.some((r) => r.text.trim()));
</script>

<div class="desc" class:open>
  <div class="top">
    {#if views}<span>{views}</span>{/if}
    {#if when}<span>{when}</span>{/if}
    {#each tags as tg, i (i)}<span class="tag">{tg.text}</span>{/each}
  </div>
  {#if hasText}
    <div class="body" class:clamp={!open} bind:this={body}>
      <Runs runs={info.description} videoId={info.id} {onseek} />
    </div>
  {/if}
  <button
    type="button"
    class="toggle"
    class:less={open}
    class:compact={!open && !overflows && hasText}
    aria-expanded={open}
    onclick={() => (open = !open)}
  >{$t(open ? "tube.watch.less" : "tube.watch.more")}</button>
</div>

<style>
  .desc {
    position: relative;
    margin-top: 12px;
    padding: 12px;
    border-radius: 12px;
    font: var(--yt-type-meta);
    color: var(--yt-text);
    background: var(--yt-tonal);
    cursor: pointer;
    transition: background var(--yt-dur-base);
  }
  .desc:not(.open):hover {
    background: var(--yt-tonal-hover);
  }
  .desc.open {
    cursor: default;
  }
  .top {
    display: flex;
    flex-wrap: wrap;
    gap: 0 8px;
    font: var(--yt-type-body-strong);
  }
  .tag {
    color: var(--yt-text-2);
  }
  .body {
    white-space: pre-wrap;
    word-break: break-word;
    margin-top: 2px;
  }
  .body.clamp {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .desc:not(.open) .toggle::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
  }
  .toggle:focus-visible {
    outline: var(--focus-ring);
    outline-offset: 2px;
    border-radius: var(--radius-xs);
  }
  .toggle {
    padding: 0;
    border: 0;
    font: var(--yt-type-body-strong);
    color: var(--yt-text);
    background: none;
    cursor: pointer;
  }
  .toggle.less {
    display: block;
    margin-top: 16px;
  }
  .toggle.compact:not(:focus-visible) {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  .toggle:focus-visible {
    outline: 2px solid var(--yt-link);
    border-radius: 4px;
  }
</style>
