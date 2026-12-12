<script lang="ts">
  import NavIcon from "./NavIcon.svelte";
  import { searchCommands } from "$lib/command-palette-nav";
  import { t } from "$lib/i18n";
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

  let inputEl = $state<HTMLInputElement | null>(null);
  let listEl = $state<HTMLDivElement | null>(null);
  let closeEl = $state<HTMLButtonElement | null>(null);
  let returnFocus: HTMLElement | null = null;

  let open = $derived(isCommandPaletteOpen());
  let query = $derived(getCommandPaletteQuery());
  let selectedIndex = $derived(getCommandPaletteSelectedIndex());
  let allItems = $derived(getCommandPaletteItems());

  let filtered = $derived(searchCommands(allItems, query));
  let selectedId = $derived(filtered[selectedIndex] ? `command-option-${selectedIndex}` : undefined);

  $effect(() => {
    if (open && inputEl) {
      const a = document.activeElement;
      if (a instanceof HTMLElement && !a.closest(".mac-command-palette")) returnFocus = a;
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
    closeCommandPalette();
    if (returnFocus?.isConnected) returnFocus.focus({ preventScroll: true });
    returnFocus = null;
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
      e.preventDefault();
      if (document.activeElement === inputEl) closeEl?.focus();
      else inputEl?.focus();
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
    <div class="mac-command-palette" role="dialog" aria-modal="true" tabindex="-1" aria-label={$t("command_palette.open")}>
      <div class="mac-command-input-row">
        <svg viewBox="0 0 20 20" width="18" height="18" fill="currentColor" aria-hidden="true">
          <path d="M8.5 2.5a6 6 0 1 0 3.67 10.74l3.8 3.79a1 1 0 0 0 1.41-1.41l-3.79-3.8A6 6 0 0 0 8.5 2.5zM4.5 8.5a4 4 0 1 1 8 0 4 4 0 0 1-8 0z" />
        </svg>
        <input
          bind:this={inputEl}
          class="mac-command-input"
          type="search"
          placeholder={$t("command_palette.placeholder")}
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
        <button type="button" class="kbd mac-command-close" bind:this={closeEl} onclick={dismiss} aria-label={$t("common.close")} aria-keyshortcuts="Escape">esc</button>
      </div>
      <div class="mac-command-list" id="command-palette-list" role="listbox" aria-label={$t("command_palette.open")} bind:this={listEl}>
        {#each filtered as item, i (item.id)}
          {#if !query.trim() && item.group !== filtered[i - 1]?.group}
            <div class="mac-command-group" role="presentation">{item.group}</div>
          {/if}
          <button
            type="button"
            class="mac-command-item"
            class:selected={i === selectedIndex}
            role="option"
            id={`command-option-${i}`}
            tabindex="-1"
            aria-selected={i === selectedIndex}
            onclick={() => runCommandPaletteSelected(filtered, i)}
            onmousemove={() => setCommandPaletteSelectedIndex(i)}
          >
            {#if item.icon}
              <NavIcon icon={item.icon} size={24} />
            {:else if item.id === "action-paste"}
              <svg viewBox="0 0 24 24" width="24" height="20" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
                <path d="M9 5H7a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-2M9 5a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v2H9z" />
              </svg>
            {:else}
              <NavIcon icon="settings" size={24} />
            {/if}
            <span class="mac-command-item-label">{item.label}</span>
            {#if query.trim()}
              <span class="mac-command-item-group">{item.group}</span>
            {/if}
          </button>
        {:else}
          <div class="mac-command-empty" role="status">{$t("command_palette.empty")}</div>
        {/each}
      </div>
      <div class="mac-command-footer">
        <span><span class="kbd">↑</span><span class="kbd">↓</span> {$t("command_palette.navigate")}</span>
        <span><span class="kbd">↩</span> {$t("command_palette.select")}</span>
      </div>
    </div>
  </div>
{/if}
