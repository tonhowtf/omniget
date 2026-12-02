<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { open as openUrl } from "@tauri-apps/plugin-shell";
  import { t } from "$lib/i18n";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import {
    queryLibrary,
    listCategories,
    createCategory,
    deleteCategory,
    setItemCategory,
    addItemTag,
    removeItemTag,
    deleteLibraryItem,
    proposeAiOrganization,
    applyAiOrganization,
    shareItemToAi,
    getReplayUrl,
    convertLibraryItem,
    formatDuration,
    formatFileSize,
    type LibraryItem,
    type CategoriesSummary,
    type AiOrganizePlan,
  } from "$lib/gallery/api";

  const KINDS = ["all", "video", "audio", "image", "web"] as const;
  const CONVERT_PRESETS = ["to_prores", "to_webm", "to_mov", "to_mp3", "to_flac"] as const;

  let items = $state<LibraryItem[]>([]);
  let total = $state(0);
  let summary = $state<CategoriesSummary>({
    categories: [],
    uncategorized_count: 0,
    total_count: 0,
  });
  let selectedKind = $state<(typeof KINDS)[number]>("all");
  let selectedCategory = $state<number | "all" | "uncategorized">("all");
  let searchQuery = $state("");
  let loading = $state(true);
  let busyId = $state<number | null>(null);
  let aiLoading = $state(false);
  let aiPlan = $state<AiOrganizePlan | null>(null);
  let newCategoryName = $state("");
  let newTagByItem = $state<Record<number, string>>({});
  let selectedIds = $state<number[]>([]);

  let loadSeq = 0;

  async function refresh() {
    const seq = ++loadSeq;
    loading = true;
    try {
      const [page, cats] = await Promise.all([
        queryLibrary({
          q: searchQuery.trim() || undefined,
          kind: selectedKind,
          category_id: typeof selectedCategory === "number" ? selectedCategory : undefined,
          uncategorized: selectedCategory === "uncategorized",
          limit: 80,
          offset: 0,
        }),
        listCategories(),
      ]);
      if (seq !== loadSeq) return;
      items = page.items;
      total = page.total;
      summary = cats;
    } catch (e) {
      if (seq === loadSeq) {
        showToast("error", String(e));
      }
    } finally {
      if (seq === loadSeq) loading = false;
    }
  }

  onMount(() => {
    void refresh();
    let unlisten: (() => void) | null = null;
    listen("library-updated", () => {
      void refresh();
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  });

  function selectKind(k: (typeof KINDS)[number]) {
    selectedKind = k;
    void refresh();
  }

  function selectCategory(c: number | "all" | "uncategorized") {
    selectedCategory = c;
    void refresh();
  }

  async function handleCreateCategory() {
    const name = newCategoryName.trim();
    if (!name) return;
    try {
      await createCategory(name);
      newCategoryName = "";
      await refresh();
    } catch (e) {
      showToast("error", String(e));
    }
  }

  async function handleDeleteCategory(id: number) {
    try {
      await deleteCategory(id);
      if (selectedCategory === id) selectedCategory = "all";
      await refresh();
    } catch (e) {
      showToast("error", String(e));
    }
  }

  async function handleShareAi(item: LibraryItem) {
    busyId = item.id;
    try {
      const bundle = await shareItemToAi(item.id);
      showToast(
        "success",
        $t("gallery.share_ai_ready", { count: bundle.frames.length }) as string
      );
    } catch (e) {
      showToast("error", String(e));
    } finally {
      busyId = null;
    }
  }

  async function handleOpenReplay(item: LibraryItem) {
    busyId = item.id;
    try {
      const url = await getReplayUrl(item.id);
      await openUrl(url);
    } catch (e) {
      showToast("error", String(e));
    } finally {
      busyId = null;
    }
  }

  async function handleConvert(item: LibraryItem, preset: string) {
    if (!preset) return;
    busyId = item.id;
    try {
      const res = await convertLibraryItem(item.file_path, preset);
      showToast("success", $t("gallery.convert_done", { path: res.output_path }) as string);
    } catch (e) {
      showToast("error", String(e));
    } finally {
      busyId = null;
    }
  }

  async function handleAssignCategory(itemId: number, raw: string) {
    const cid = raw ? Number(raw) : null;
    try {
      await setItemCategory(itemId, cid);
      await refresh();
    } catch (e) {
      showToast("error", String(e));
    }
  }

  async function handleAddTag(itemId: number) {
    const tag = (newTagByItem[itemId] ?? "").trim();
    if (!tag) return;
    try {
      await addItemTag(itemId, tag);
      newTagByItem = { ...newTagByItem, [itemId]: "" };
      await refresh();
    } catch (e) {
      showToast("error", String(e));
    }
  }

  async function handleRemoveTag(itemId: number, tag: string) {
    try {
      await removeItemTag(itemId, tag);
      await refresh();
    } catch (e) {
      showToast("error", String(e));
    }
  }

  async function handleDeleteItem(item: LibraryItem, trashFile: boolean) {
    busyId = item.id;
    try {
      await deleteLibraryItem(item.id, trashFile);
      selectedIds = selectedIds.filter((id) => id !== item.id);
      await refresh();
    } catch (e) {
      showToast("error", String(e));
    } finally {
      busyId = null;
    }
  }

  async function handleAiOrganize() {
    aiLoading = true;
    try {
      aiPlan = await proposeAiOrganization();
    } catch (e) {
      showToast("error", String(e));
    } finally {
      aiLoading = false;
    }
  }

  async function handleAiApply() {
    if (!aiPlan) return;
    aiLoading = true;
    try {
      const res = await applyAiOrganization(aiPlan);
      aiPlan = null;
      showToast(
        "success",
        $t("gallery.ai_applied", {
          updated: res.items_updated,
          categories: res.categories_created,
        }) as string
      );
      await refresh();
    } catch (e) {
      showToast("error", String(e));
    } finally {
      aiLoading = false;
    }
  }

  function toggleSelect(id: number) {
    if (selectedIds.includes(id)) {
      selectedIds = selectedIds.filter((x) => x !== id);
    } else {
      selectedIds = [...selectedIds, id];
    }
  }

  async function batchMoveCategory(raw: string) {
    const cid = raw ? Number(raw) : null;
    for (const id of selectedIds) {
      await setItemCategory(id, cid);
    }
    selectedIds = [];
    await refresh();
  }
</script>

<div class="gallery-shell">
  <aside class="gallery-rail">
    <div class="rail-header">
      <h2>{$t("gallery.categories")}</h2>
      <button
        type="button"
        class="ai-btn"
        onclick={handleAiOrganize}
        disabled={aiLoading || summary.total_count === 0}
      >
        {aiLoading ? $t("gallery.ai_working") : $t("gallery.ai_organize")}
      </button>
    </div>

    <nav class="rail-list">
      <button
        type="button"
        class="rail-item"
        class:active={selectedCategory === "all"}
        onclick={() => selectCategory("all")}
      >
        <span>{$t("gallery.all_items")}</span>
        <span class="count">{summary.total_count}</span>
      </button>
      <button
        type="button"
        class="rail-item"
        class:active={selectedCategory === "uncategorized"}
        onclick={() => selectCategory("uncategorized")}
      >
        <span>{$t("gallery.uncategorized")}</span>
        <span class="count">{summary.uncategorized_count}</span>
      </button>

      {#each summary.categories as cat (cat.id)}
        <div class="rail-cat-row">
          <button
            type="button"
            class="rail-item"
            class:active={selectedCategory === cat.id}
            onclick={() => selectCategory(cat.id)}
          >
            <span class="cat-name">{cat.name}</span>
            <span class="count">{cat.count}</span>
          </button>
          <button
            type="button"
            class="rail-del"
            aria-label={$t("gallery.delete_category") as string}
            onclick={() => handleDeleteCategory(cat.id)}
          >
            ×
          </button>
        </div>
      {/each}
    </nav>

    <form
      class="new-cat-form"
      onsubmit={(e) => {
        e.preventDefault();
        void handleCreateCategory();
      }}
    >
      <input
        type="text"
        bind:value={newCategoryName}
        placeholder={$t("gallery.new_category_placeholder") as string}
      />
      <button type="submit" disabled={!newCategoryName.trim()}>+</button>
    </form>
  </aside>

  <section class="gallery-main">
    <header class="gallery-topbar">
      <div class="kind-tabs" role="tablist">
        {#each KINDS as kind (kind)}
          <button
            type="button"
            role="tab"
            aria-selected={selectedKind === kind}
            class="kind-tab"
            class:active={selectedKind === kind}
            onclick={() => selectKind(kind)}
          >
            {$t(`gallery.kind_${kind}`)}
          </button>
        {/each}
      </div>

      <form
        class="search-form"
        onsubmit={(e) => {
          e.preventDefault();
          void refresh();
        }}
      >
        <input
          type="search"
          bind:value={searchQuery}
          placeholder={$t("gallery.search_placeholder") as string}
          oninput={() => void refresh()}
        />
      </form>
    </header>

    {#if selectedIds.length > 0}
      <div class="batch-bar">
        <span>{$t("gallery.selected_count", { count: selectedIds.length })}</span>
        <select
          onchange={(e) => {
            const v = (e.currentTarget as HTMLSelectElement).value;
            void batchMoveCategory(v);
          }}
        >
          <option value="">{$t("gallery.move_to_category")}</option>
          {#each summary.categories as cat (cat.id)}
            <option value={cat.id}>{cat.name}</option>
          {/each}
        </select>
        <button type="button" onclick={() => (selectedIds = [])}>
          {$t("gallery.clear_selection")}
        </button>
      </div>
    {/if}

    {#if loading && items.length === 0}
      <div class="empty-state">{$t("gallery.loading")}</div>
    {:else if items.length === 0}
      <div class="empty-state">
        <h3>{$t("gallery.empty_title")}</h3>
        <p>{$t("gallery.empty_desc")}</p>
      </div>
    {:else}
      <div class="result-meta">
        {$t("gallery.showing_count", { shown: items.length, total })}
      </div>
      <div class="gallery-grid">
        {#each items as item (item.id)}
          <article class="media-card" class:selected={selectedIds.includes(item.id)}>
            <div class="card-top">
              <label class="select-check">
                <input
                  type="checkbox"
                  checked={selectedIds.includes(item.id)}
                  onchange={() => toggleSelect(item.id)}
                />
                <span class="badge">{item.kind}</span>
              </label>
              <div class="badges">
                {#if item.is_clip}
                  <span class="badge accent">{$t("gallery.badge_clip")}</span>
                {/if}
                {#if item.is_live}
                  <span class="badge accent">{$t("gallery.badge_live")}</span>
                {/if}
                {#if item.format}
                  <span class="badge">{item.format.toUpperCase()}</span>
                {/if}
                {#if item.duration_secs}
                  <span class="badge">{formatDuration(item.duration_secs)}</span>
                {/if}
              </div>
            </div>

            <h3 class="card-title" title={item.title}>{item.title}</h3>
            <div class="card-sub">
              {#if item.source_site}
                <span>{item.source_site}</span>
              {/if}
              {#if item.size_bytes > 0}
                <span>{formatFileSize(item.size_bytes)}</span>
              {/if}
            </div>

            <div class="tag-row">
              {#each item.tags as tag (tag)}
                <button
                  type="button"
                  class="tag-chip"
                  onclick={() => handleRemoveTag(item.id, tag)}
                  title={$t("gallery.remove_tag") as string}
                >
                  #{tag} ×
                </button>
              {/each}
              <form
                class="tag-form"
                onsubmit={(e) => {
                  e.preventDefault();
                  void handleAddTag(item.id);
                }}
              >
                <input
                  type="text"
                  value={newTagByItem[item.id] ?? ""}
                  oninput={(e) => {
                    newTagByItem = {
                      ...newTagByItem,
                      [item.id]: (e.currentTarget as HTMLInputElement).value,
                    };
                  }}
                  placeholder={$t("gallery.add_tag_placeholder") as string}
                />
              </form>
            </div>

            <div class="card-actions">
              {#if item.kind === "page" || item.kind === "site"}
                <button
                  type="button"
                  class="act-btn primary"
                  disabled={busyId === item.id}
                  onclick={() => handleOpenReplay(item)}
                >
                  {$t("gallery.open_offline")}
                </button>
              {:else}
                <button
                  type="button"
                  class="act-btn primary"
                  disabled={busyId === item.id}
                  onclick={() => handleShareAi(item)}
                >
                  {$t("gallery.send_to_ai")}
                </button>
                <select
                  class="act-select"
                  disabled={busyId === item.id}
                  onchange={(e) => {
                    const sel = e.currentTarget as HTMLSelectElement;
                    const preset = sel.value;
                    sel.value = "";
                    void handleConvert(item, preset);
                  }}
                >
                  <option value="">{$t("gallery.convert")}</option>
                  {#each CONVERT_PRESETS as preset (preset)}
                    <option value={preset}>{$t(`gallery.preset_${preset}`)}</option>
                  {/each}
                </select>
              {/if}

              <select
                class="act-select"
                value={item.category_id ?? ""}
                onchange={(e) =>
                  handleAssignCategory(item.id, (e.currentTarget as HTMLSelectElement).value)}
              >
                <option value="">{$t("gallery.uncategorized")}</option>
                {#each summary.categories as cat (cat.id)}
                  <option value={cat.id}>{cat.name}</option>
                {/each}
              </select>

              <button
                type="button"
                class="act-btn danger"
                disabled={busyId === item.id}
                onclick={() => handleDeleteItem(item, false)}
              >
                {$t("gallery.remove")}
              </button>
            </div>
          </article>
        {/each}
      </div>
    {/if}
  </section>

  {#if aiPlan}
    <div class="modal-backdrop" role="dialog" aria-modal="true">
      <div class="modal-card">
        <h3>{$t("gallery.ai_preview_title")}</h3>
        <p>{$t("gallery.ai_preview_desc")}</p>
        <div class="plan-cats">
          {#each aiPlan.categories as cat (cat)}
            <span class="badge accent">{cat}</span>
          {/each}
        </div>
        <div class="plan-summary">
          {$t("gallery.ai_preview_count", { count: aiPlan.assignments.length })}
        </div>
        <div class="modal-actions">
          <button type="button" class="act-btn" onclick={() => (aiPlan = null)}>
            {$t("gallery.cancel")}
          </button>
          <button type="button" class="act-btn primary" disabled={aiLoading} onclick={handleAiApply}>
            {$t("gallery.ai_confirm")}
          </button>
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  .gallery-shell {
    display: grid;
    grid-template-columns: 230px 1fr;
    gap: 16px;
    height: 100%;
    padding: 16px;
    box-sizing: border-box;
  }
  .gallery-rail {
    display: flex;
    flex-direction: column;
    gap: 12px;
    border-right: 1px solid var(--border-subtle, rgba(255, 255, 255, 0.08));
    padding-right: 12px;
  }
  .rail-header {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .rail-header h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }
  .ai-btn {
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid rgba(240, 78, 35, 0.5);
    background: rgba(240, 78, 35, 0.14);
    color: inherit;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .ai-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .rail-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    flex: 1;
    overflow-y: auto;
  }
  .rail-cat-row {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .rail-item {
    flex: 1;
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 7px 10px;
    border-radius: 8px;
    border: 0;
    background: transparent;
    color: inherit;
    font-size: 13px;
    cursor: pointer;
    text-align: left;
  }
  .rail-item.active,
  .rail-item:hover {
    background: rgba(255, 255, 255, 0.08);
  }
  .rail-del {
    border: 0;
    background: transparent;
    color: inherit;
    opacity: 0.5;
    cursor: pointer;
    padding: 4px 6px;
  }
  .rail-del:hover {
    opacity: 1;
  }
  .count {
    font-size: 11px;
    opacity: 0.65;
  }
  .new-cat-form {
    display: flex;
    gap: 6px;
  }
  .new-cat-form input {
    flex: 1;
    min-width: 0;
    padding: 6px 8px;
    border-radius: 7px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: transparent;
    color: inherit;
    font-size: 12px;
  }
  .new-cat-form button {
    padding: 6px 10px;
    border-radius: 7px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: rgba(255, 255, 255, 0.06);
    color: inherit;
    cursor: pointer;
  }
  .gallery-main {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
  }
  .gallery-topbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .kind-tabs {
    display: flex;
    gap: 4px;
    padding: 3px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.05);
  }
  .kind-tab {
    padding: 6px 12px;
    border: 0;
    border-radius: 7px;
    background: transparent;
    color: inherit;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .kind-tab.active {
    background: rgba(240, 78, 35, 0.22);
  }
  .search-form input {
    width: 280px;
    max-width: 100%;
    padding: 7px 10px;
    border-radius: 8px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: rgba(255, 255, 255, 0.04);
    color: inherit;
    font-size: 13px;
  }
  .batch-bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-radius: 10px;
    background: rgba(240, 78, 35, 0.14);
    font-size: 12px;
  }
  .result-meta {
    font-size: 12px;
    opacity: 0.7;
  }
  .gallery-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(290px, 1fr));
    gap: 12px;
    overflow-y: auto;
    padding-bottom: 24px;
  }
  .media-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    border-radius: 12px;
    border: 1px solid rgba(255, 255, 255, 0.1);
    background: rgba(255, 255, 255, 0.03);
  }
  .media-card.selected {
    border-color: rgba(240, 78, 35, 0.75);
  }
  .card-top {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 6px;
  }
  .select-check {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .badges {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .badge {
    padding: 2px 6px;
    border-radius: 999px;
    font-size: 10px;
    font-weight: 600;
    background: rgba(255, 255, 255, 0.08);
  }
  .badge.accent {
    background: rgba(240, 78, 35, 0.22);
  }
  .card-title {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .card-sub {
    display: flex;
    gap: 10px;
    font-size: 12px;
    opacity: 0.7;
  }
  .tag-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }
  .tag-chip {
    padding: 2px 7px;
    border-radius: 999px;
    border: 0;
    background: rgba(255, 255, 255, 0.08);
    color: inherit;
    font-size: 11px;
    cursor: pointer;
  }
  .tag-form input {
    width: 84px;
    padding: 2px 6px;
    border-radius: 6px;
    border: 1px dashed rgba(255, 255, 255, 0.18);
    background: transparent;
    color: inherit;
    font-size: 11px;
  }
  .card-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: auto;
    padding-top: 4px;
  }
  .act-btn,
  .act-select {
    padding: 5px 8px;
    border-radius: 7px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: rgba(255, 255, 255, 0.05);
    color: inherit;
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
  }
  .act-btn.primary {
    background: rgba(240, 78, 35, 0.22);
    border-color: rgba(240, 78, 35, 0.55);
  }
  .act-btn.danger:hover {
    background: rgba(239, 68, 68, 0.25);
  }
  .empty-state {
    padding: 48px 16px;
    text-align: center;
    opacity: 0.75;
  }
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.55);
    display: grid;
    place-items: center;
    z-index: 1000;
  }
  .modal-card {
    width: min(440px, 92vw);
    padding: 20px;
    border-radius: 14px;
    background: var(--surface-elevated, #1c1d22);
    border: 1px solid rgba(255, 255, 255, 0.12);
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .plan-cats {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .modal-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
