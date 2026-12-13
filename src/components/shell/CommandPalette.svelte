<script lang="ts">
  import { goto } from "$app/navigation";
  import { invoke } from "@tauri-apps/api/core";
  import NavIcon from "./NavIcon.svelte";
  import SidebarGlyph from "./SidebarGlyph.svelte";
  import { t } from "$lib/i18n";
  import {
    getAppearancePresentation,
    getSettings,
    updateSettings,
    type CuratedDesign,
  } from "$lib/stores/settings-store.svelte";
  import { getDownloads } from "$lib/stores/download-store.svelte";
  import {
    buildDeepSettingsAndActions,
    buildDynamicSettingsMatches,
    buildFallbackCommands,
    searchQuickItems,
    type QuickSearchItem,
  } from "$lib/quick-search-index";
  import {
    closeCommandPalette,
    getCommandPaletteItems,
    getCommandPaletteQuery,
    getCommandPaletteSelectedIndex,
    isCommandPaletteOpen,
    moveCommandPaletteSelection,
    openCommandPalette,
    runCommandPaletteSelected,
    setCommandPaletteQuery,
    setCommandPaletteSelectedIndex,
  } from "$lib/stores/command-palette-store.svelte";

  const CORE_GLYPH_ICONS = new Set(["home", "downloads", "global", "superpowers", "world", "settings", "community", "palette", "youtube"]);

  let dialogEl = $state<HTMLDivElement | null>(null);
  let inputEl = $state<HTMLInputElement | null>(null);
  let listEl = $state<HTMLDivElement | null>(null);
  let returnFocus: HTMLElement | null = null;
  let lastPointer = { x: -1, y: -1 };
  const FOCUSABLE = 'button:not([disabled]):not([tabindex="-1"]), input:not([disabled]):not([tabindex="-1"]), a[href]:not([tabindex="-1"]), [tabindex]:not([tabindex="-1"])';

  let open = $derived(isCommandPaletteOpen());
  let query = $derived(getCommandPaletteQuery());
  let selectedIndex = $derived(getCommandPaletteSelectedIndex());
  let baseItems = $derived(getCommandPaletteItems());

  function toggleMode() {
    const current = getAppearancePresentation().resolvedMode;
    void updateSettings({ appearance: { mode: current === "dark" ? "light" : "dark" } });
  }

  function applyDesign(design: CuratedDesign) {
    void updateSettings({ appearance: { preset: design } });
  }

  function openDownloadsFolder() {
    const dir = getSettings()?.download.default_output_dir;
    if (dir) {
      void invoke("open_path_default", { path: dir }).catch(() => goto("/downloads"));
    } else {
      void goto("/downloads");
    }
  }

  function toggleClipboardWatch() {
    const current = getSettings()?.download.clipboard_detection ?? false;
    void updateSettings({ download: { clipboard_detection: !current } });
  }

  let catalogItems = $derived.by<QuickSearchItem[]>(() => {
    if (!open) return [];
    const deep = buildDeepSettingsAndActions((k, vars) => $t(k, vars) as string, {
      navigate: (href) => void goto(href),
      toggleMode,
      applyDesign,
      openDownloadsFolder,
      toggleClipboardWatch,
    });
    const downloadsGroup = ($t("command_palette.group_downloads") as string) || "Downloads";
    const recentDownloads: QuickSearchItem[] = [...getDownloads().values()]
      .slice(0, 12)
      .map((item) => ({
        id: `dl-${item.id}`,
        icon: "downloads",
        label: item.name || item.url || String(item.id),
        subtitle: item.platform,
        group: downloadsGroup,
        keywords: `${item.name ?? ""} ${item.platform ?? ""} ${item.status} ${item.url ?? ""}`,
        action: () => void goto("/downloads"),
      }));
    return [...baseItems, ...deep, ...recentDownloads];
  });

  let filtered = $derived.by<QuickSearchItem[]>(() => {
    if (!open) return [];
    const trimmed = query.trim();
    const direct = searchQuickItems(catalogItems, trimmed, 16);
    if (!trimmed) return direct;
    const seenIds = new Set(direct.map((item) => item.id));
    const dynamicSettings = buildDynamicSettingsMatches(
      trimmed,
      (k, vars) => $t(k, vars) as string,
      (href) => void goto(href),
      seenIds,
      5,
    );
    const merged = [...direct, ...dynamicSettings].slice(0, 18);
    if (merged.length > 0) return merged;
    return buildFallbackCommands(trimmed, (k, vars) => $t(k, vars) as string, (href) => void goto(href));
  });

  let selectedId = $derived(filtered[selectedIndex] ? `command-option-${selectedIndex}` : undefined);

  $effect(() => {
    if (open && inputEl) {
      const a = document.activeElement;
      if (a instanceof HTMLElement && !a.closest(".mac-command-palette")) returnFocus = a;
      lastPointer = { x: -1, y: -1 };
      inputEl.focus();
      inputEl.select();
    }
  });

  $effect(() => {
    if (selectedIndex > 0 && selectedIndex >= filtered.length) {
      setCommandPaletteSelectedIndex(0);
    }
  });

  $effect(() => {
    if (!open || !listEl) return;
    if (!selectedIndex) listEl.scrollTop = 0;
    else if (selectedId) document.getElementById(selectedId)?.scrollIntoView({ block: "nearest" });
  });

  function dismiss() {
    const target = returnFocus;
    returnFocus = null;
    closeCommandPalette();
    if (target?.isConnected) target.focus({ preventScroll: true });
  }

  function trapFocus(e: KeyboardEvent) {
    if (!dialogEl) return;
    const focusables = Array.from(dialogEl.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
      (el) => el.offsetParent !== null,
    );
    if (focusables.length === 0) {
      e.preventDefault();
      dialogEl.focus();
      return;
    }
    const first = focusables[0];
    const last = focusables[focusables.length - 1];
    const active = document.activeElement as HTMLElement | null;
    e.preventDefault();
    if (!active || !dialogEl.contains(active)) {
      (e.shiftKey ? last : first).focus();
      return;
    }
    const idx = focusables.indexOf(active);
    const nextIdx = e.shiftKey
      ? (idx <= 0 ? focusables.length - 1 : idx - 1)
      : (idx < 0 || idx >= focusables.length - 1 ? 0 : idx + 1);
    focusables[nextIdx].focus();
  }

  $effect(() => {
    if (!open || !dialogEl) return;
    const onFocusIn = (e: FocusEvent) => {
      // WHY: Bail immediately once closeCommandPalette() flips open=false before effect teardown runs.
      if (!isCommandPaletteOpen() || !dialogEl) return;
      const target = e.target as Node | null;
      if (target && !dialogEl.contains(target)) {
        inputEl?.focus({ preventScroll: true });
      }
    };
    document.addEventListener("focusin", onFocusIn);
    return () => document.removeEventListener("focusin", onFocusIn);
  });

  function onItemPointerMove(e: PointerEvent, index: number) {
    // WHY: Guard against stationary pointer hover hijacking arrow-key navigation during scroll.
    const dx = Math.abs(e.clientX - lastPointer.x);
    const dy = Math.abs(e.clientY - lastPointer.y);
    if (lastPointer.x === -1 || dx > 4 || dy > 4) {
      lastPointer = { x: e.clientX, y: e.clientY };
      if (selectedIndex !== index) setCommandPaletteSelectedIndex(index);
    }
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.isComposing || e.keyCode === 229) return;
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      if (open) dismiss();
      else openCommandPalette();
      return;
    }
    if (!open) return;
    if (e.key === "Escape") {
      e.preventDefault();
      dismiss();
    } else if (e.key === "Tab") {
      trapFocus(e);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      inputEl?.focus();
      moveCommandPaletteSelection(e.key === "ArrowDown" ? 1 : -1, filtered.length);
    } else if (e.key === "Enter" && document.activeElement === inputEl) {
      e.preventDefault();
      runCommandPaletteSelected(filtered);
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#if open}
  <div class="mac-command-backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && dismiss()}>
    <div bind:this={dialogEl} class="mac-command-palette" role="dialog" aria-modal="true" tabindex="-1" aria-label={$t("command_palette.open")}>
      <div class="mac-command-input-row">
        <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <circle cx="9" cy="9" r="5.5" />
          <path d="m13.5 13.5 3.5 3.5" />
        </svg>
        <input
          bind:this={inputEl}
          class="mac-command-input"
          type="search"
          placeholder={$t("command_palette.search_shortcut_hint")}
          value={query}
          oninput={(e) => setCommandPaletteQuery((e.target as HTMLInputElement).value)}
          spellcheck="false"
          autocomplete="off"
          role="combobox"
          aria-label={$t("command_palette.open")}
          aria-expanded="true"
          aria-activedescendant={selectedId}
          aria-controls="command-palette-list"
          aria-autocomplete="list"
        />
        <button type="button" class="kbd mac-command-close" onclick={dismiss} aria-label={$t("common.close")} aria-keyshortcuts="Escape">esc</button>
      </div>
      <div class="mac-command-list" id="command-palette-list" role="listbox" aria-label={$t("command_palette.open")} bind:this={listEl}>
        {#if !query.trim() && filtered.length > 0}
          <div class="mac-command-group" role="presentation">{$t("command_palette.suggested")}</div>
        {/if}
        {#each filtered as item, i (item.id)}
          <button
            type="button"
            class="mac-command-item"
            class:selected={i === selectedIndex}
            role="option"
            id={`command-option-${i}`}
            tabindex="-1"
            aria-selected={i === selectedIndex}
            onclick={() => runCommandPaletteSelected(filtered, i)}
            onpointermove={(e) => onItemPointerMove(e, i)}
          >
            {#if item.icon && CORE_GLYPH_ICONS.has(item.icon)}
              <SidebarGlyph icon={item.icon === "palette" ? "superpowers" : item.icon} size={18} active={i === selectedIndex} />
            {:else if item.icon}
              <NavIcon icon={item.icon} size={22} />
            {:else if item.id === "action-paste"}
              <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M9 5H7a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-2M9 5a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v2H9z" />
              </svg>
            {:else}
              <SidebarGlyph icon="settings" size={18} active={i === selectedIndex} />
            {/if}
            <span class="cmd-copy">
              <span class="mac-command-item-label">{item.label}</span>
              {#if item.subtitle}
                <span class="cmd-sub">{item.subtitle}</span>
              {/if}
            </span>
            <span class="mac-command-item-group">{item.group}</span>
          </button>
        {:else}
          <div class="mac-command-empty" role="status">
            <p>{$t("command_palette.empty")}</p>
            <p class="cmd-empty-hint">{$t("command_palette.empty_hint")}</p>
          </div>
        {/each}
      </div>
      <div class="mac-command-footer">
        <span><span class="kbd">↑</span><span class="kbd">↓</span> {$t("command_palette.navigate")}</span>
        <span><span class="kbd">↩</span> {$t("command_palette.select")}</span>
        <span class="cmd-footer-hint">{$t("command_palette.empty_hint")}</span>
      </div>
    </div>
  </div>
{/if}

<style>
  .cmd-copy {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    overflow: hidden;
  }

  .cmd-sub {
    font-size: var(--text-xs);
    color: var(--text-dim);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex-shrink: 1;
  }

  .cmd-empty-hint {
    margin-block-start: var(--space-1);
    font-size: var(--text-xs);
    color: var(--text-dim);
  }

  .cmd-footer-hint {
    margin-inline-start: auto;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
