<script lang="ts">
  import { formatBytes } from "$lib/stores/download-store.svelte";
  import { t } from "$lib/i18n";

  export type FileTreeEntry = {
    index: number;
    path: string;
    size_bytes: number;
    meta?: string;
  };

  type TreeNode = {
    name: string;
    fullPath: string;
    folders: TreeNode[];
    files: FileTreeEntry[];
    indices: number[];
    totalBytes: number;
  };

  type TypeGroup = "video" | "audio" | "docs" | "archives" | "images";

  const TYPE_EXTS: Record<TypeGroup, Set<string>> = {
    video: new Set(["mp4", "mkv", "webm", "mov", "avi", "m4v", "ts", "flv", "wmv", "mpg", "mpeg"]),
    audio: new Set(["mp3", "flac", "wav", "m4a", "aac", "ogg", "opus", "wma", "alac"]),
    docs: new Set(["pdf", "epub", "mobi", "txt", "md", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "csv", "json", "xml"]),
    archives: new Set(["zip", "7z", "rar", "tar", "gz", "xz", "bz2", "zst", "iso", "dmg"]),
    images: new Set(["jpg", "jpeg", "png", "webp", "gif", "avif", "bmp", "svg", "tiff"]),
  };

  let {
    entries,
    selected,
    onChange,
    maxHeight = 240,
  }: {
    entries: FileTreeEntry[];
    selected: Set<number>;
    onChange: (next: Set<number>) => void;
    maxHeight?: number;
  } = $props();

  let query = $state("");
  let collapsed = $state(new Set<string>());

  function extOf(path: string): string {
    const base = path.replace(/\\/g, "/").split("/").pop() ?? "";
    const dot = base.lastIndexOf(".");
    return dot > 0 && dot < base.length - 1 ? base.slice(dot + 1).toLowerCase() : "";
  }

  let filteredEntries = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return entries;
    return entries.filter((e) => e.path.toLowerCase().includes(q));
  });

  function buildTree(list: FileTreeEntry[]): TreeNode {
    const root: TreeNode = { name: "", fullPath: "", folders: [], files: [], indices: [], totalBytes: 0 };
    const folderMap = new Map<string, TreeNode>([["", root]]);

    for (const entry of list) {
      const parts = entry.path.replace(/\\/g, "/").split("/").filter(Boolean);
      const fileName = parts.pop() ?? entry.path;
      let parentPath = "";
      let parent = root;
      for (const seg of parts) {
        const nextPath = parentPath ? `${parentPath}/${seg}` : seg;
        let folder = folderMap.get(nextPath);
        if (!folder) {
          folder = { name: seg, fullPath: nextPath, folders: [], files: [], indices: [], totalBytes: 0 };
          folderMap.set(nextPath, folder);
          parent.folders.push(folder);
        }
        parent = folder;
        parentPath = nextPath;
      }
      parent.files.push({ ...entry, path: fileName });
    }

    function finalize(node: TreeNode) {
      node.folders.sort((a, b) => a.name.localeCompare(b.name));
      node.files.sort((a, b) => a.path.localeCompare(b.path));
      const ids: number[] = [];
      let bytes = 0;
      for (const f of node.folders) {
        finalize(f);
        ids.push(...f.indices);
        bytes += f.totalBytes;
      }
      for (const file of node.files) {
        ids.push(file.index);
        bytes += file.size_bytes;
      }
      node.indices = ids;
      node.totalBytes = bytes;
    }

    finalize(root);
    return root;
  }

  let tree = $derived(buildTree(filteredEntries));

  let selectedBytes = $derived.by(() => {
    let total = 0;
    for (const e of entries) {
      if (selected.has(e.index)) total += e.size_bytes;
    }
    return total;
  });

  function toggleOne(index: number) {
    const next = new Set(selected);
    if (next.has(index)) next.delete(index);
    else next.add(index);
    onChange(next);
  }

  function toggleMany(indices: number[]) {
    const allChecked = indices.length > 0 && indices.every((i) => selected.has(i));
    const next = new Set(selected);
    for (const i of indices) {
      if (allChecked) next.delete(i);
      else next.add(i);
    }
    onChange(next);
  }

  function selectAll() {
    onChange(new Set(entries.map((e) => e.index)));
  }

  function selectNone() {
    onChange(new Set());
  }

  function selectByType(group: TypeGroup) {
    const exts = TYPE_EXTS[group];
    const matching = entries.filter((e) => exts.has(extOf(e.path))).map((e) => e.index);
    if (matching.length === 0) return;
    const allAlready = matching.every((i) => selected.has(i));
    const next = new Set(selected);
    if (allAlready) {
      for (const i of matching) next.delete(i);
    } else {
      for (const i of matching) next.add(i);
    }
    onChange(next);
  }

  function toggleCollapse(path: string) {
    const next = new Set(collapsed);
    if (next.has(path)) next.delete(path);
    else next.add(path);
    collapsed = next;
  }

  function folderState(node: TreeNode): "all" | "some" | "none" {
    let hit = 0;
    for (const idx of node.indices) {
      if (selected.has(idx)) hit++;
    }
    if (hit === 0) return "none";
    if (hit === node.indices.length) return "all";
    return "some";
  }

  let presentTypes = $derived.by(() => {
    const found: TypeGroup[] = [];
    for (const group of ["video", "audio", "docs", "archives", "images"] as TypeGroup[]) {
      const exts = TYPE_EXTS[group];
      if (entries.some((e) => exts.has(extOf(e.path)))) found.push(group);
    }
    return found;
  });
</script>

{#snippet renderNode(node: TreeNode, depth: number)}
  {#each node.folders as folder (folder.fullPath)}
    {@const state = folderState(folder)}
    {@const isOpen = !collapsed.has(folder.fullPath)}
    <li class="ft-folder" style:--depth={depth}>
      <div class="ft-row">
        <button
          type="button"
          class="ft-chevron"
          class:open={isOpen}
          aria-expanded={isOpen}
          aria-label={folder.name}
          onclick={() => toggleCollapse(folder.fullPath)}
        >▸</button>
        <label class="ft-label">
          <input
            type="checkbox"
            checked={state === "all"}
            indeterminate={state === "some"}
            onchange={() => toggleMany(folder.indices)}
          />
          <span class="ft-name ft-folder-name" title={folder.fullPath}>{folder.name}/</span>
          <span class="ft-size">{formatBytes(folder.totalBytes)}</span>
        </label>
      </div>
      {#if isOpen}
        <ul class="ft-list">
          {@render renderNode(folder, depth + 1)}
        </ul>
      {/if}
    </li>
  {/each}
  {#each node.files as file (file.index)}
    <li class="ft-file" style:--depth={depth}>
      <label class="ft-label">
        <input
          type="checkbox"
          checked={selected.has(file.index)}
          onchange={() => toggleOne(file.index)}
        />
        <span class="ft-name" title={file.path}>{file.path}</span>
        {#if file.meta}
          <span class="ft-meta">{file.meta}</span>
        {/if}
        <span class="ft-size">{formatBytes(file.size_bytes)}</span>
      </label>
    </li>
  {/each}
{/snippet}

<div class="ft-wrap">
  <div class="ft-head">
    <span class="ft-summary">
      {$t("downloads.tree.selected_summary", {
        selected: selected.size,
        total: entries.length,
        size: formatBytes(selectedBytes),
      })}
    </span>
    <div class="ft-bulk">
      <button type="button" class="ft-link" onclick={selectAll}>{$t("omnibox.playlist_all")}</button>
      <button type="button" class="ft-link" onclick={selectNone}>{$t("omnibox.playlist_none")}</button>
    </div>
  </div>

  {#if entries.length > 6}
    <input
      type="search"
      class="ft-search"
      bind:value={query}
      placeholder={$t("downloads.tree.search_placeholder") as string}
      aria-label={$t("downloads.tree.search_placeholder") as string}
    />
  {/if}

  {#if presentTypes.length > 1}
    <div class="ft-chips">
      {#each presentTypes as group (group)}
        <button type="button" class="ft-chip" onclick={() => selectByType(group)}>
          {$t(`downloads.tree.type_${group}`)}
        </button>
      {/each}
    </div>
  {/if}

  <ul class="ft-list ft-root" style:max-height="{maxHeight}px">
    {@render renderNode(tree, 0)}
  </ul>
</div>

<style>
  .ft-wrap {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    width: 100%;
  }

  .ft-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .ft-summary {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }

  .ft-bulk {
    display: flex;
    gap: var(--space-3);
  }

  .ft-link {
    background: none;
    border: none;
    padding: 0;
    font: inherit;
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--accent-hi);
    cursor: pointer;
  }

  .ft-link:hover {
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .ft-search {
    width: 100%;
    height: 30px;
    padding: 0 var(--space-2);
    border-radius: var(--radius-sm);
    border: var(--hairline) solid var(--content-border);
    background: var(--surface);
    color: var(--text);
    font: inherit;
    font-size: var(--text-sm);
  }

  .ft-chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
  }

  .ft-chip {
    padding: 2px var(--space-2);
    border: none;
    border-radius: var(--radius-full);
    background: var(--fill-1);
    color: var(--text-muted);
    font: inherit;
    font-size: var(--text-xs, 11px);
    cursor: pointer;
  }

  .ft-chip:hover {
    background: var(--accent-soft);
    color: var(--text);
  }

  .ft-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
  }

  .ft-root {
    overflow-y: auto;
  }

  .ft-row {
    display: flex;
    align-items: center;
    gap: 4px;
    padding-inline-start: calc(var(--depth, 0) * 14px);
  }

  .ft-file {
    padding-inline-start: calc(var(--depth, 0) * 14px + 18px);
  }

  .ft-chevron {
    width: 16px;
    height: 16px;
    border: none;
    background: transparent;
    color: var(--text-dim);
    cursor: pointer;
    padding: 0;
    font-size: 11px;
    line-height: 1;
    flex-shrink: 0;
    transition: transform 120ms ease;
  }

  .ft-chevron.open {
    transform: rotate(90deg);
  }

  .ft-label {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1;
    padding: 3px 2px;
    font-size: var(--text-sm);
    color: var(--text);
    cursor: pointer;
  }

  .ft-name {
    min-width: 0;
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ft-folder-name {
    font-weight: 500;
  }

  .ft-meta {
    font-size: var(--text-xs, 11px);
    color: var(--text-faint);
    flex-shrink: 0;
  }

  .ft-size {
    font-size: var(--text-xs, 11px);
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }
</style>
