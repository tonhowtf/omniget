<script lang="ts">
  import { t } from "$lib/i18n";
  import {
    collectDownloadable,
    findThumbnail,
    nodeCategory,
    platformVisual,
    summarizeCurriculum,
    type CurriculumCategory,
    type GdTreeNode,
  } from "$lib/global/platform-visuals";
  import PlatformLogo from "./PlatformLogo.svelte";

  let {
    course,
    connectorId = null,
    connectorLabel = "",
    selected,
    collapsed,
    outDir,
    maxHeight = $bindable<number | null>(null),
    captionFormat = null,
    busy = false,
    showBack = false,
    onBack,
    onCaptionFormatChange,
    onToggleNode,
    onToggleCollapse,
    onSelectAll,
    onSelectNone,
    onSelectIds,
    onExpandAll,
    onCollapseAll,
    onPickOutDir,
    onDownload,
  }: {
    course: GdTreeNode;
    connectorId?: string | null;
    connectorLabel?: string;
    selected: Set<string>;
    collapsed: Set<string>;
    outDir: string;
    maxHeight: number | null;
    captionFormat?: "vtt" | "srt" | null;
    busy?: boolean;
    showBack?: boolean;
    onBack?: () => void;
    onCaptionFormatChange?: (format: "vtt" | "srt") => void;
    onToggleNode: (node: GdTreeNode) => void;
    onToggleCollapse: (node: GdTreeNode) => void;
    onSelectAll: () => void;
    onSelectNone: () => void;
    onSelectIds?: (ids: string[]) => void;
    onExpandAll?: () => void;
    onCollapseAll?: () => void;
    onPickOutDir: () => void;
    onDownload: () => void;
  } = $props();

  const KINDS = new Set([
    "folder",
    "video",
    "audio",
    "file",
    "subtitle",
    "text",
    "link",
    "hls",
    "dash",
    "document",
    "image",
    "quiz",
  ]);

  let visual = $derived(platformVisual(connectorId || course.title));
  let cover = $derived(findThumbnail(course));
  let imgFailed = $state(false);
  let lessonQuery = $state("");
  let activeCategory = $state<CurriculumCategory>("all");

  $effect(() => {
    void cover;
    imgFailed = false;
  });

  $effect(() => {
    void course.id;
    lessonQuery = "";
    activeCategory = "all";
  });

  let downloadable = $derived(collectDownloadable(course));
  let summary = $derived(summarizeCurriculum(course));
  let selectedCount = $derived(downloadable.filter((n) => selected.has(n.id)).length);
  let folderIds = $derived(collectFolderIds(course));
  let anyCollapsed = $derived(folderIds.some((id) => collapsed.has(id)));

  let categoryChips = $derived.by(() => {
    const all: { id: CurriculumCategory; labelKey: string; count: number }[] = [
      { id: "video", labelKey: "global_dl.cat_videos", count: summary.videos },
      { id: "subtitle", labelKey: "global_dl.cat_subtitles", count: summary.subtitles },
      { id: "attachment", labelKey: "global_dl.cat_attachments", count: summary.attachments },
      { id: "quiz", labelKey: "global_dl.cat_quizzes", count: summary.quizzes },
    ];
    const chips = all.filter((c) => c.count > 0);
    if (chips.length < 2) return [];
    return [{ id: "all" as CurriculumCategory, labelKey: "global_dl.cat_all", count: summary.total }, ...chips];
  });

  function collectFolderIds(n: GdTreeNode): string[] {
    const out: string[] = [];
    for (const c of n.children ?? []) {
      if (c.children?.length) {
        out.push(c.id, ...collectFolderIds(c));
      }
    }
    return out;
  }

  function filterTree(nodes: GdTreeNode[], q: string, cat: CurriculumCategory): GdTreeNode[] {
    if (!q && cat === "all") return nodes;
    const out: GdTreeNode[] = [];
    for (const n of nodes) {
      if (n.children?.length) {
        const titleHit = !!q && n.title.toLowerCase().includes(q);
        const kids = filterTree(n.children, titleHit ? "" : q, cat);
        if (kids.length) out.push({ ...n, children: kids });
      } else {
        const catOk = cat === "all" || (!n.drm && nodeCategory(n) === cat);
        const queryOk = !q || n.title.toLowerCase().includes(q) || n.kind.toLowerCase().includes(q);
        if (catOk && queryOk) out.push(n);
      }
    }
    return out;
  }

  let visibleChildren = $derived(
    filterTree(course.children ?? [], lessonQuery.trim().toLowerCase(), activeCategory),
  );

  let visibleDownloadableIds = $derived(
    visibleChildren.flatMap((n) => collectDownloadable(n)).map((n) => n.id),
  );

  let isFiltered = $derived(Boolean(lessonQuery.trim()) || activeCategory !== "all");

  function leafIds(n: GdTreeNode): string[] {
    return collectDownloadable(n).map((x) => x.id);
  }

  function checkState(n: GdTreeNode): "all" | "some" | "none" {
    const ids = leafIds(n);
    if (!ids.length) return "none";
    const c = ids.filter((i) => selected.has(i)).length;
    return c === 0 ? "none" : c === ids.length ? "all" : "some";
  }

  function selectedIn(n: GdTreeNode): number {
    return leafIds(n).filter((i) => selected.has(i)).length;
  }

  function kindLabel(k: string) {
    return $t(`global_dl.kind.${KINDS.has(k) ? k : "file"}`);
  }

  function nodeTitle(n: GdTreeNode) {
    return n.source?.format === "ytdlp" ? n.title.replace(/\s*\(yt-dlp\)$/, "") : n.title;
  }

  function shortPath(p: string) {
    const parts = p.split(/[\\/]/).filter(Boolean);
    return parts.length > 2 ? `…/${parts.slice(-2).join("/")}` : p;
  }
</script>

{#snippet kindIcon(kind: string)}
  {#if kind === "video" || kind === "hls" || kind === "dash"}
    <svg class="k-ic" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <polygon points="5.5 3.5 13 8 5.5 12.5 5.5 3.5" />
    </svg>
  {:else if kind === "audio"}
    <svg class="k-ic" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M6 12V4l7-1.5V10.5" />
      <circle cx="4.5" cy="12" r="1.5" />
      <circle cx="11.5" cy="10.5" r="1.5" />
    </svg>
  {:else if kind === "subtitle"}
    <svg class="k-ic" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <rect x="2" y="3.5" width="12" height="9" rx="1.5" />
      <path d="M4.5 9.5h3M9.5 9.5h2M4.5 7h5" />
    </svg>
  {:else if kind === "document" || kind === "text" || kind === "quiz"}
    <svg class="k-ic" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M4 2.5h5.5L13 6v7.5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-10a1 1 0 0 1 1-1z" />
      <path d="M5.5 9h5M5.5 11.5h3.5" />
    </svg>
  {:else}
    <svg class="k-ic" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M8 2.5v7.5M5 7l3 3 3-3M3 13h10" />
    </svg>
  {/if}
{/snippet}

{#snippet lessonItem(n: GdTreeNode, depth: number)}
  {@const isFolder = !!n.children?.length}
  {@const st = checkState(n)}
  {@const isOpen = isFiltered || !collapsed.has(n.id)}
  {#if isFolder}
    {@const total = leafIds(n).length}
    {@const picked = selectedIn(n)}
    <li class="module" class:module-nested={depth > 0}>
      <div class="module-head">
        <button
          type="button"
          class="twisty"
          onclick={() => onToggleCollapse(n)}
          aria-label={$t("global_dl.toggle") as string}
          aria-expanded={isOpen}
        >
          <svg class="chev" class:chev-open={isOpen} viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <polyline points="6 4 10 8 6 12" />
          </svg>
        </button>
        <label class="module-check">
          <input
            type="checkbox"
            checked={st === "all"}
            indeterminate={st === "some"}
            disabled={total === 0}
            onchange={() => onToggleNode(n)}
          />
          <span class="module-title" title={nodeTitle(n)}>{nodeTitle(n)}</span>
        </label>
        <span class="module-count">{picked}/{total}</span>
      </div>
      {#if isOpen}
        <ul class="lesson-list">
          {#each n.children ?? [] as c (c.id)}
            {@render lessonItem(c, depth + 1)}
          {/each}
        </ul>
      {/if}
    </li>
  {:else}
    <li class="lesson" class:lesson-drm={n.drm}>
      <label class="lesson-row">
        <input
          type="checkbox"
          checked={selected.has(n.id)}
          disabled={n.drm || !n.source}
          onchange={() => onToggleNode(n)}
        />
        <span class="kind-pill kind-{n.kind}">
          {@render kindIcon(n.kind)}
          <span>{kindLabel(n.kind)}</span>
        </span>
        <span class="lesson-title" title={nodeTitle(n)}>{nodeTitle(n)}</span>
      </label>
      {#if n.drm}
        <span class="badge-drm" title={$t("global_dl.drm_tooltip") as string}>{$t("global_dl.drm")}</span>
      {:else if n.source?.format === "ytdlp"}
        <span class="note">{$t("global_dl.note_handoff")}</span>
      {:else if n.note}
        <span class="note">{n.note}</span>
      {/if}
    </li>
  {/if}
{/snippet}

<section class="curriculum">
  <div class="banner" style:background={visual.gradient}>
    {#if showBack && onBack}
      <button type="button" class="back-btn" onclick={onBack}>
        <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M10 3.5 5.5 8 10 12.5" />
        </svg>
        {$t("global_dl.back_to_courses")}
      </button>
    {/if}

    <div class="banner-main">
      <div class="thumb">
        {#if cover && !imgFailed}
          <img src={cover} alt="" decoding="async" onerror={() => (imgFailed = true)} />
        {:else}
          <div class="thumb-fallback" aria-hidden="true">
            <PlatformLogo id={connectorId} name="" size={42} rounded="md" />
          </div>
        {/if}
      </div>

      <div class="banner-copy">
        <div class="banner-pills">
          {#if connectorLabel}
            <span class="pill-brand" style:--brand={visual.color}>
              <PlatformLogo id={connectorId} name="" size={16} rounded="sm" />
              <span>{connectorLabel}</span>
            </span>
          {/if}
          {#if summary.videos > 0}
            <span class="pill-meta">{$t("global_dl.summary_videos", { count: summary.videos })}</span>
          {/if}
          {#if summary.subtitles > 0}
            <span class="pill-meta">{$t("global_dl.summary_subtitles", { count: summary.subtitles })}</span>
          {/if}
          {#if summary.attachments > 0}
            <span class="pill-meta">{$t("global_dl.summary_attachments", { count: summary.attachments })}</span>
          {/if}
          {#if summary.quizzes > 0}
            <span class="pill-meta">{$t("global_dl.summary_quizzes", { count: summary.quizzes })}</span>
          {/if}
          {#if summary.videos === 0 && summary.subtitles === 0 && summary.attachments === 0 && summary.quizzes === 0}
            <span class="pill-meta">{$t("global_dl.items_count", { count: downloadable.length })}</span>
          {/if}
          {#if summary.drm > 0}
            <span class="pill-drm" title={$t("global_dl.drm_tooltip") as string}>
              {$t("global_dl.summary_drm_skipped", { count: summary.drm })}
            </span>
          {/if}
        </div>
        <h2 title={course.title}>{course.title}</h2>
      </div>
    </div>

    {#if categoryChips.length > 0}
      <div class="category-bar" role="tablist" aria-label={$t("global_dl.filter_category") as string}>
        {#each categoryChips as chip (chip.id)}
          <button
            type="button"
            role="tab"
            class="cat-chip"
            class:active={activeCategory === chip.id}
            aria-selected={activeCategory === chip.id}
            onclick={() => (activeCategory = chip.id)}
          >
            <span>{$t(chip.labelKey)}</span>
            <span class="cat-count">{chip.count}</span>
          </button>
        {/each}
      </div>
    {/if}

    {#if downloadable.length > 1 || folderIds.length > 1}
      <div class="curriculum-tools">
        {#if downloadable.length > 4}
          <div class="lesson-search-wrap">
            <svg class="lesson-search-ic" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="9" cy="9" r="5.5" />
              <path d="M13.5 13.5L17 17" />
            </svg>
            <input
              type="search"
              class="lesson-search"
              bind:value={lessonQuery}
              placeholder={$t("global_dl.filter_lessons") as string}
              aria-label={$t("global_dl.filter_lessons") as string}
              spellcheck="false"
            />
          </div>
        {/if}
        <div class="banner-select">
          {#if folderIds.length > 1 && onExpandAll && onCollapseAll && !isFiltered}
            <button type="button" class="btn btn-ghost btn-sm" onclick={() => (anyCollapsed ? onExpandAll() : onCollapseAll())}>
              {$t(anyCollapsed ? "global_dl.expand_all" : "global_dl.collapse_all")}
            </button>
          {/if}
          {#if isFiltered && onSelectIds && visibleDownloadableIds.length > 0}
            <button type="button" class="btn btn-ghost btn-sm" onclick={() => onSelectIds(visibleDownloadableIds)}>
              {$t("global_dl.select_visible", { count: visibleDownloadableIds.length })}
            </button>
          {/if}
          {#if downloadable.length > 1}
            <button type="button" class="btn btn-ghost btn-sm" onclick={onSelectAll}>{$t("global_dl.select_all")}</button>
            <button type="button" class="btn btn-ghost btn-sm" onclick={onSelectNone}>{$t("global_dl.select_none")}</button>
          {/if}
        </div>
      </div>
    {/if}
  </div>

  {#if visibleChildren.length === 0 && isFiltered}
    <div class="no-matches" role="status">
      <p>
        {lessonQuery.trim()
          ? $t("global_dl.no_matching_lessons", { query: lessonQuery.trim() })
          : $t("global_dl.no_category_items")}
      </p>
      <button
        type="button"
        class="btn btn-ghost btn-sm"
        onclick={() => {
          lessonQuery = "";
          activeCategory = "all";
        }}
      >
        {$t("global_dl.reset_filters")}
      </button>
    </div>
  {:else}
    <ul class="modules">
      {#each visibleChildren as child (child.id)}
        {@render lessonItem(child, 0)}
      {/each}
    </ul>
  {/if}

  <footer class="bar">
    <div class="bar-field">
      <span class="note">{$t("global_dl.folder")}</span>
      <button
        type="button"
        class="btn btn-ghost btn-sm path"
        onclick={onPickOutDir}
        title={outDir}
        aria-label={`${$t("global_dl.folder_change")}: ${outDir}`}
      >
        <svg class="bar-ic" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M2 4.5A1.5 1.5 0 0 1 3.5 3h3l1.3 1.5h4.7A1.5 1.5 0 0 1 14 6v5.5A1.5 1.5 0 0 1 12.5 13h-9A1.5 1.5 0 0 1 2 11.5v-7z" />
        </svg>
        <span>{shortPath(outDir)}</span>
      </button>
    </div>

    <label class="bar-field">
      <span class="note">{$t("global_dl.quality")}</span>
      <select bind:value={maxHeight}>
        <option value={null}>{$t("global_dl.best_quality")}</option>
        <option value={1080}>1080p</option>
        <option value={720}>720p</option>
        <option value={480}>480p</option>
      </select>
    </label>

    {#if captionFormat && onCaptionFormatChange}
      <label class="bar-field">
        <span class="note">{$t("global_dl.captions_format")}</span>
        <select
          value={captionFormat}
          onchange={(e) => onCaptionFormatChange((e.currentTarget as HTMLSelectElement).value as "vtt" | "srt")}
        >
          <option value="vtt">VTT</option>
          <option value="srt">SRT</option>
        </select>
      </label>
    {/if}

    <button
      type="button"
      class="btn btn-primary bar-cta"
      onclick={onDownload}
      disabled={selectedCount === 0 || busy}
    >
      {$t("global_dl.download_selected", { count: selectedCount })}
    </button>
  </footer>
</section>

<style>
  .curriculum {
    display: flex;
    flex-direction: column;
    background: var(--surface);
    border: var(--hairline, 1px) solid var(--content-border);
    border-radius: var(--radius-xl);
    overflow: hidden;
    max-height: 76vh;
  }

  .banner {
    padding: var(--space-4);
    border-block-end: var(--hairline, 1px) solid var(--content-border);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .back-btn {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    background: color-mix(in srgb, var(--surface) 84%, transparent);
    color: var(--text);
    border: var(--hairline, 1px) solid var(--content-border);
    border-radius: var(--radius-full);
    padding: 4px 12px;
    font-size: var(--text-xs);
    font-weight: 500;
    cursor: pointer;
    transition: background var(--duration-fast, 120ms) var(--ease-out, ease-out);
  }

  @media (hover: hover) {
    .back-btn:hover {
      background: var(--surface-hi, var(--surface));
    }
  }

  .back-btn:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .banner-main {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    flex-wrap: wrap;
  }

  .thumb {
    width: 112px;
    aspect-ratio: 16 / 9;
    border-radius: var(--radius-md);
    overflow: hidden;
    border: var(--hairline, 1px) solid var(--content-border);
    background: var(--surface);
    flex-shrink: 0;
  }

  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .thumb-fallback {
    width: 100%;
    height: 100%;
    display: grid;
    place-items: center;
    background: color-mix(in srgb, var(--surface-hi, var(--surface)) 75%, transparent);
  }

  .banner-copy {
    flex: 1;
    min-width: 200px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .banner-copy h2 {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-lg);
    font-weight: var(--display-weight, 600);
    line-height: 1.3;
  }

  .banner-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
  }

  .pill-brand,
  .pill-meta,
  .pill-drm {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: var(--text-xs);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    padding: 2px 9px;
    border-radius: var(--radius-full);
  }

  .pill-brand {
    padding-inline-start: 4px;
    background: color-mix(in srgb, var(--brand) 16%, var(--surface));
    color: var(--text);
    border: var(--hairline, 1px) solid color-mix(in srgb, var(--brand) 34%, transparent);
  }

  .pill-meta {
    background: var(--fill-2, var(--surface-hi));
    color: var(--text-muted);
  }

  .pill-drm {
    background: color-mix(in srgb, var(--error) 18%, transparent);
    color: var(--text);
  }

  .category-bar {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .cat-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding-inline: 10px;
    border-radius: var(--radius-full);
    border: var(--hairline, 1px) solid var(--content-border);
    background: color-mix(in srgb, var(--surface) 82%, transparent);
    color: var(--text-muted);
    font: inherit;
    font-size: var(--text-xs);
    font-weight: 500;
    cursor: pointer;
    transition: background var(--duration-fast, 120ms) var(--ease-out, ease-out), color var(--duration-fast, 120ms) var(--ease-out, ease-out), border-color var(--duration-fast, 120ms) var(--ease-out, ease-out);
  }

  @media (hover: hover) {
    .cat-chip:hover {
      background: var(--surface-hi, var(--fill-2));
      color: var(--text);
    }
  }

  .cat-chip.active {
    background: var(--accent-soft);
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    color: var(--text);
    font-weight: 600;
  }

  .cat-chip:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .cat-count {
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
    opacity: 0.78;
  }

  .curriculum-tools {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .lesson-search-wrap {
    position: relative;
    display: flex;
    align-items: center;
    flex: 1;
    min-width: 180px;
    max-width: 300px;
  }

  .lesson-search-ic {
    position: absolute;
    inset-inline-start: 9px;
    width: 13px;
    height: 13px;
    color: var(--text-dim);
    pointer-events: none;
  }

  .lesson-search {
    width: 100%;
    height: var(--control-h, 28px);
    padding-inline: 28px 10px;
    border-radius: var(--radius-md);
    border: var(--hairline, 1px) solid var(--content-border);
    background: color-mix(in srgb, var(--surface) 88%, transparent);
    color: var(--text);
    font-size: var(--text-xs);
  }

  .lesson-search:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .banner-select {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-inline-start: auto;
  }

  .no-matches {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-6) var(--space-4);
    text-align: center;
    font-size: var(--text-sm);
    color: var(--text-dim);
  }

  .no-matches p {
    margin: 0;
  }

  .modules {
    list-style: none;
    margin: 0;
    padding: var(--space-3) var(--space-4);
    overflow-y: auto;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .module {
    /* Without this the flex column squeezes every module to a line and cuts its lessons off. */
    flex-shrink: 0;
    border: var(--hairline, 1px) solid var(--content-border);
    border-radius: var(--radius-lg);
    background: color-mix(in srgb, var(--bg) 45%, var(--surface));
    overflow: hidden;
  }

  .module-nested {
    margin-block: 4px;
    margin-inline: 18px 0;
  }

  .module-head {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    background: color-mix(in srgb, var(--surface-hi, var(--surface)) 55%, transparent);
  }

  .twisty {
    width: 22px;
    height: 22px;
    display: grid;
    place-items: center;
    background: none;
    border: none;
    color: var(--text-dim);
    cursor: pointer;
    padding: 0;
    border-radius: var(--radius-sm);
  }

  @media (hover: hover) {
    .twisty:hover {
      background: var(--fill-2);
      color: var(--text);
    }
  }

  .twisty:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .chev {
    width: 14px;
    height: 14px;
    transition: transform var(--duration-fast, 140ms) var(--ease-out, ease-out);
  }

  .chev-open {
    transform: rotate(90deg);
  }

  .module-check {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1;
    min-width: 0;
    cursor: pointer;
  }

  .module-title {
    font-size: var(--text-sm);
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .module-count {
    font-size: var(--text-xs);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: var(--text-dim);
    background: var(--fill-2);
    padding: 2px 8px;
    border-radius: var(--radius-full);
    flex-shrink: 0;
  }

  .lesson-list {
    list-style: none;
    margin: 0;
    padding-block: 4px 8px;
    padding-inline: 28px 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .lesson {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 8px;
    border-radius: var(--radius-sm);
  }

  @media (hover: hover) {
    .lesson:hover {
      background: color-mix(in srgb, var(--fill-2) 60%, transparent);
    }
  }

  .lesson-drm {
    opacity: 0.58;
  }

  .lesson-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1;
    min-width: 0;
    cursor: pointer;
  }

  .lesson-title {
    font-size: var(--text-sm);
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .kind-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: var(--text-caption);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.03em;
    padding: 2px 7px;
    border-radius: var(--radius-sm);
    background: var(--fill-2);
    color: var(--text-dim);
    flex-shrink: 0;
  }

  .k-ic {
    width: 11px;
    height: 11px;
  }

  .kind-hls,
  .kind-dash,
  .kind-video {
    background: color-mix(in srgb, var(--blue, var(--info)) 16%, transparent);
    color: var(--text);
  }

  .kind-subtitle {
    background: color-mix(in srgb, var(--purple, var(--accent)) 16%, transparent);
    color: var(--text);
  }

  .kind-document,
  .kind-file {
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    color: var(--text);
  }

  .kind-audio {
    background: color-mix(in srgb, var(--teal, var(--success)) 16%, transparent);
    color: var(--text);
  }

  .badge-drm {
    font-size: var(--text-caption);
    font-weight: 600;
    padding: 2px 7px;
    border-radius: var(--radius-sm);
    background: color-mix(in srgb, var(--error) 22%, transparent);
    cursor: help;
  }

  .note {
    color: var(--text-dim);
    font-size: var(--text-xs);
  }

  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-block-start: var(--hairline, 1px) solid var(--content-border);
    background: color-mix(in srgb, var(--surface-hi, var(--surface)) 50%, var(--surface));
  }

  .bar-field {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .bar-field select {
    background: var(--surface);
    color: var(--text);
    border: var(--hairline, 1px) solid var(--content-border);
    border-radius: var(--radius-md);
    padding: 4px 8px;
    font-size: var(--text-sm);
  }

  .bar-field select:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .path {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 240px;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .bar-ic {
    width: 14px;
    height: 14px;
    flex-shrink: 0;
  }

  .bar-cta {
    margin-inline-start: auto;
  }

  @media (prefers-reduced-motion: reduce) {
    .back-btn,
    .cat-chip,
    .chev {
      transition: none;
    }
  }
</style>
