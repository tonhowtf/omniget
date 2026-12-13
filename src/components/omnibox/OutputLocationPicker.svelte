<script lang="ts">
  import { tick } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { t } from "$lib/i18n";
  import { getSettings, updateSettings } from "$lib/stores/settings-store.svelte";

  let {
    selectedOutputDir = $bindable<string>(""),
  } = $props();

  let settings = $derived(getSettings());
  let savedDirs = $derived(settings?.download.saved_output_dirs ?? []);
  let defaultDir = $derived(settings?.download.default_output_dir ?? "");

  let isDropdownOpen = $state(false);
  let mutating = $state(false);
  let pendingWrites = 0;
  let writeChain: Promise<void> = Promise.resolve();
  let picker: HTMLDivElement;
  let trigger: HTMLButtonElement;

  function closeMenu() {
    isDropdownOpen = false;
    trigger.focus();
  }

  function dismissOutside(event: Event) {
    if (isDropdownOpen && event.target instanceof Node && !picker.contains(event.target)) isDropdownOpen = false;
  }

  async function openMenu(last = false) {
    isDropdownOpen = true;
    await tick();
    if (!isDropdownOpen || !picker?.isConnected) return;
    const buttons = picker.querySelectorAll<HTMLButtonElement>(".location-picker-option:enabled");
    (last ? buttons[buttons.length - 1] : picker.querySelector<HTMLButtonElement>(".active") ?? buttons[0])?.focus();
  }

  function navigate(event: KeyboardEvent) {
    if (event.defaultPrevented || event.isComposing || !(event.target instanceof Element) || !picker.contains(event.target)) return;
    if (event.key === "Escape" && isDropdownOpen) {
      event.preventDefault();
      closeMenu();
      return;
    }
    if (!["ArrowUp", "ArrowDown", "Home", "End"].includes(event.key)) return;
    if (!isDropdownOpen && !event.key.startsWith("Arrow")) return;
    event.preventDefault();
    if (!isDropdownOpen || event.target === trigger) {
      void openMenu(event.key === "ArrowUp" || event.key === "End");
      return;
    }
    const options = Array.from(picker.querySelectorAll<HTMLButtonElement>(".location-picker-option:enabled"));
    const row = event.target.closest("li");
    const index = options.findIndex((option) => row?.contains(option));
    const next = event.key === "Home" ? 0 : event.key === "End" ? options.length - 1
      : (index + (event.key === "ArrowDown" ? 1 : -1) + options.length) % options.length;
    options[next]?.focus();
  }

  function enqueueSavedDirsUpdate(mutator: (dirs: string[]) => string[]) {
    pendingWrites += 1;
    mutating = true;
    const run = writeChain
      .then(async () => {
        const current = getSettings()?.download.saved_output_dirs ?? [];
        const next = mutator(current);
        if (next.length === current.length && next.every((dir, i) => dir === current[i])) {
          return;
        }
        await updateSettings({ download: { saved_output_dirs: next } });
      })
      .finally(() => {
        pendingWrites -= 1;
        if (pendingWrites === 0) mutating = false;
      });
    writeChain = run.catch(() => {});
    return run;
  }

  async function handleBrowse() {
    closeMenu();
    const picked = await open({
      directory: true,
      title: $t("settings.download.choose_folder"),
    });
    if (!picked) return;

    const newPath = picked as string;
    selectedOutputDir = newPath;

    if (newPath === defaultDir) return;
    await enqueueSavedDirsUpdate((dirs) =>
      dirs.includes(newPath) ? dirs : [...dirs, newPath],
    );
  }

  function pickDir(path: string) {
    selectedOutputDir = path;
    closeMenu();
  }

  async function removeDir(e: MouseEvent, path: string) {
    e.stopPropagation();
    const row = (e.currentTarget as HTMLElement).closest("li");
    const next = row?.nextElementSibling?.querySelector<HTMLButtonElement>(".location-picker-option:not(.browse-btn)")
      ?? row?.previousElementSibling?.querySelector<HTMLButtonElement>(".location-picker-option");
    next?.focus();
    if (selectedOutputDir === path) {
      selectedOutputDir = defaultDir;
    }
    await enqueueSavedDirsUpdate((dirs) => dirs.filter((d) => d !== path));
  }
</script>

<svelte:window onkeydown={navigate} onpointerdown={dismissOutside} onfocusin={dismissOutside} />

<div class="location-picker" bind:this={picker}>
  <button
    type="button"
    class="location-picker-trigger"
    bind:this={trigger}
    onclick={() => isDropdownOpen ? closeMenu() : void openMenu()}
    aria-expanded={isDropdownOpen}
  >
    <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"></path>
    </svg>
    <span class="location-picker-label">{$t('settings.download.section_output')}:</span>
    <span class="location-picker-value" dir="ltr" title={selectedOutputDir || defaultDir}>{selectedOutputDir || defaultDir}</span>
    <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <polyline points="6 9 12 15 18 9" />
    </svg>
  </button>

  {#if isDropdownOpen}
    <ul class="location-picker-menu" aria-label={$t('settings.download.section_output')}>
      <li class="location-picker-item-wrapper">
        <button
          type="button"
          class="location-picker-option"
          class:active={selectedOutputDir === defaultDir || !selectedOutputDir}
          aria-pressed={selectedOutputDir === defaultDir || !selectedOutputDir}
          onclick={() => pickDir(defaultDir)}
        >
          <span class="location-picker-option-alias">{$t('settings.download.default_output_dir')}</span>
          <span class="location-picker-option-meta" dir="ltr" title={defaultDir}>{defaultDir}</span>
        </button>
      </li>

      {#each savedDirs as dir (dir)}
        <li class="location-picker-item-wrapper">
          <button
            type="button"
            class="location-picker-option"
            class:active={selectedOutputDir === dir}
            aria-pressed={selectedOutputDir === dir}
            onclick={() => pickDir(dir)}
          >
            <span class="location-picker-option-meta" dir="ltr" title={dir}>{dir}</span>
          </button>
          <button 
            type="button" 
            class="location-picker-remove" 
            onclick={(e) => removeDir(e, dir)}
            disabled={mutating}
            aria-label={`${$t("settings.download.remove_saved_dir")} ${dir}`}
            title={$t("settings.download.remove_saved_dir")}
            >
            <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <line x1="18" y1="6" x2="6" y2="18"></line>
              <line x1="6" y1="6" x2="18" y2="18"></line>
            </svg>
          </button>
        </li>
      {/each}

      <li class="location-picker-item-wrapper">
        <button
          type="button"
          class="location-picker-option browse-btn"
          disabled={mutating}
          onclick={handleBrowse}
        >
          <span class="location-picker-option-alias">{$t('settings.download.choose_folder')}...</span>
        </button>
      </li>
    </ul>
  {/if}
</div>

<style>
  .location-picker {
    position: relative;
    display: inline-flex;
    width: 100%;
    max-width: 100%;
  }

  .location-picker-trigger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 10px;
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--gray);
    background: var(--button);
    border: none;
    border-radius: calc(var(--border-radius) - 2px);
    cursor: pointer;
    box-shadow: var(--button-box-shadow);
    width: 100%;
    text-align: start;
    overflow: hidden;
  }

  .location-picker-trigger:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  @media (hover: hover) {
    .location-picker-trigger:hover {
      background: var(--button-hover);
      color: var(--secondary);
    }
  }

  .location-picker-label {
    color: var(--gray);
    white-space: nowrap;
  }

  .location-picker-value {
    color: var(--secondary);
    font-weight: 600;
    flex-grow: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-align: start;
  }

  .location-picker-menu {
    position: absolute;
    top: calc(100% + 4px);
    left: 0;
    right: 0;
    z-index: 30;
    margin: 0;
    padding: 4px;
    list-style: none;
    background: var(--popup-bg);
    border-radius: var(--border-radius);
    box-shadow: var(--elev-2);
    max-height: 250px;
    overflow-y: auto;
  }

  .location-picker-item-wrapper {
    display: flex;
    align-items: stretch;
    width: 100%;
  }

  .location-picker-option {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    justify-content: center;
    gap: 2px;
    flex-grow: 1;
    padding: 8px 10px;
    font-size: var(--text-sm);
    color: var(--secondary);
    background: transparent;
    border: none;
    border-radius: calc(var(--border-radius) - 4px);
    text-align: start;
    cursor: pointer;
    overflow: hidden;
  }

  .location-picker-remove {
    background: transparent;
    border: none;
    color: var(--gray);
    cursor: pointer;
    padding: 0 10px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .location-picker-remove:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .location-picker-remove:hover {
    color: var(--danger);
  }

  .location-picker-menu button:focus-visible {
    outline: var(--focus-ring);
    outline-offset: -2px;
  }

  @media (hover: hover) {
    .location-picker-option:hover {
      background: var(--button-hover);
    }
  }

  .location-picker-option.active {
    background: var(--button-elevated);
  }

  .location-picker-option-alias {
    color: var(--secondary);
    font-weight: 500;
  }

  .location-picker-option-meta {
    color: var(--gray);
    font-size: 11px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    width: 100%;
    text-align: start;
  }

  .browse-btn {
    align-items: center;
    flex-direction: row;
    color: var(--cta);
  }
  
  .browse-btn .location-picker-option-alias {
    color: var(--cta);
  }
</style>
