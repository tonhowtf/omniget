<script lang="ts">
  import { onDestroy } from "svelte";
  import { page } from "$app/state";
  import { t } from "$lib/i18n";
  import LoopMascot from "#components/mascot/LoopMascot.svelte";
  import SidebarGlyph from "#components/shell/SidebarGlyph.svelte";
  import NotificationBell from "#components/shell/NotificationBell.svelte";
  import { openCommandPalette } from "$lib/stores/command-palette-store.svelte";
  import { activeNavHref, type NavItem, usesSidebarDrawer } from "$lib/nav-config";
  import { isMac, shortcut } from "$lib/platform";

  interface Props {
    primaryNav?: NavItem[];
    appNav?: NavItem[];
    badgeLabel?: string;
    badgeCount?: number;
    collapsed?: boolean;
    onToggleCollapsed?: () => void;
    onShowTools?: () => void;
  }

  let {
    primaryNav = [],
    appNav = [],
    badgeLabel = "",
    badgeCount = 0,
    collapsed = false,
    onToggleCollapsed,
    onShowTools,
  }: Props = $props();

  const shortcutLabel = isMac() ? "⌃⌘S" : "Ctrl+Shift+S";
  const searchShortcut = shortcut("K");

  let viewportWidth = $state(typeof window === "undefined" ? Infinity : window.innerWidth);
  let autoCollapsed = $derived(usesSidebarDrawer(page.url.pathname, viewportWidth));
  let drawerOpen = $state(false);
  let drawer = $derived(autoCollapsed && drawerOpen);
  let railCollapsed = $derived(autoCollapsed ? !drawerOpen : collapsed);
  let collapseButton = $state<HTMLButtonElement | null>(null);
  let aside = $state<HTMLElement | null>(null);

  $effect(() => {
    if (!autoCollapsed) drawerOpen = false;
  });
  $effect(() => {
    void page.url.pathname;
    drawerOpen = false;
  });

  function closeDrawer(returnFocus: boolean) {
    if (!drawerOpen) return;
    drawerOpen = false;
    if (returnFocus) collapseButton?.focus();
  }

  function onToggle() {
    if (autoCollapsed) {
      drawerOpen = !drawerOpen;
      return;
    }
    onToggleCollapsed?.();
  }

  function onWindowKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented || event.isComposing) return;
    const combo = isMac() ? event.ctrlKey && event.metaKey && !event.shiftKey : event.ctrlKey && event.shiftKey && !event.metaKey;
    if (combo && !event.altKey && event.key.toLowerCase() === "s") {
      event.preventDefault();
      onToggle();
    } else if (drawer && event.key === "Escape") {
      event.preventDefault();
      closeDrawer(true);
    }
  }

  function onWindowPointerdown(event: PointerEvent) {
    if (drawer && aside && !aside.contains(event.target as Node)) closeDrawer(false);
  }

  let tip = $state<{ text: string; top: number; offset: number } | null>(null);
  let tipTimer: ReturnType<typeof setTimeout> | undefined;
  let warmTimer: ReturnType<typeof setTimeout> | undefined;
  let warm = false;

  function showTip(event: MouseEvent | FocusEvent, text: string) {
    if (!railCollapsed) return;
    const el = event.currentTarget as HTMLElement;
    const place = () => {
      if (!railCollapsed || !el.isConnected) return;
      const r = el.getBoundingClientRect();
      const offset = document.dir === "rtl" ? window.innerWidth - r.left : r.right;
      tip = { text, top: r.top + r.height / 2, offset: offset + 8 };
      warm = true;
    };
    clearTimeout(tipTimer);
    clearTimeout(warmTimer);
    if (warm || event.type === "focus") place();
    else tipTimer = setTimeout(place, 400);
  }

  function hideTip() {
    clearTimeout(tipTimer);
    clearTimeout(warmTimer);
    tip = null;
    warmTimer = setTimeout(() => (warm = false), 300);
  }

  $effect(() => {
    if (!railCollapsed) {
      clearTimeout(tipTimer);
      tip = null;
    }
  });

  onDestroy(() => {
    clearTimeout(tipTimer);
    clearTimeout(warmTimer);
  });

  const BOTTOM_UTILITY_HREFS = new Set(["/settings", "/community"]);

  let mainRail = $derived([
    ...primaryNav,
    ...appNav.filter((item) => !BOTTOM_UTILITY_HREFS.has(item.href)),
  ]);

  let utilityRail = $derived(
    appNav.filter((item) => BOTTOM_UTILITY_HREFS.has(item.href)),
  );

  let activeHref = $derived(activeNavHref([...primaryNav, ...appNav], page.url.pathname));

  function itemTitle(item: NavItem): string {
    return item.label || (item.labelKey ? $t(item.labelKey) : "");
  }
</script>

{#snippet navLink(item: NavItem)}
  {@const title = itemTitle(item)}
  {@const active = item.href === activeHref}
  <a
    href={item.href}
    data-sveltekit-preload-data="hover"
    class="mac-nav-item"
    class:pinned-link={item.pinned}
    class:active
    title={railCollapsed ? undefined : title}
    aria-label={item.badge === "downloads" && badgeCount > 0 ? `${title} (${badgeLabel})` : title}
    aria-current={active ? "page" : undefined}
    onmouseenter={(e) => showTip(e, title)}
    onmouseleave={hideTip}
    onfocus={(e) => showTip(e, title)}
    onblur={hideTip}
  >
    <SidebarGlyph icon={item.icon} size={18} {active} />
    <span class="mac-nav-label">{title}</span>
    {#if item.badge === "downloads" && badgeCount > 0}
      <span class="mac-nav-badge live">{badgeLabel}</span>
    {/if}
  </a>
{/snippet}

<svelte:window bind:innerWidth={viewportWidth} onkeydown={onWindowKeydown} onpointerdown={onWindowPointerdown} />

{#if drawer}<div class="sidebar-drawer-spacer" aria-hidden="true"></div>{/if}
<aside
  bind:this={aside}
  class="mac-source-list"
  class:collapsed={railCollapsed}
  class:sidebar-drawer={drawer}
  aria-label={$t("nav.section_primary")}
>
  <div class="mac-source-list-drag" data-tauri-drag-region></div>

  <div class="sidebar-brand-row">
    <a href="/" class="sidebar-brand" data-sveltekit-preload-data="hover" aria-label="OmniGet">
      <LoopMascot variant="mark" size={24} />
      <span class="sidebar-brand-name">OmniGet</span>
    </a>
    <button
      type="button"
      class="sidebar-collapse-icon"
      bind:this={collapseButton}
      onclick={onToggle}
      aria-label={railCollapsed ? $t("nav.expand_sidebar") : $t("nav.collapse_sidebar")}
      aria-keyshortcuts={isMac() ? "Control+Meta+S" : "Control+Shift+S"}
      aria-expanded={!railCollapsed}
      title={`${railCollapsed ? $t("nav.expand_sidebar") : $t("nav.collapse_sidebar")} (${shortcutLabel})`}
      onmouseenter={(e) => showTip(e, `${$t("nav.expand_sidebar")} ${shortcutLabel}`)}
      onmouseleave={hideTip}
      onfocus={(e) => showTip(e, `${$t("nav.expand_sidebar")} ${shortcutLabel}`)}
      onblur={hideTip}
    >
      <svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <rect x="2.5" y="3.5" width="15" height="13" rx="3" />
        <path d="M7.5 3.5v13" />
        {#if railCollapsed}
          <path d="M11 8l2 2-2 2" />
        {:else}
          <path d="M13 8l-2 2 2 2" />
        {/if}
      </svg>
    </button>
  </div>

  <button
    type="button"
    class="sidebar-search-btn"
    onclick={() => openCommandPalette()}
    aria-label={$t("command_palette.open") as string}
    aria-keyshortcuts="Meta+K Control+K"
    onmouseenter={(e) => showTip(e, `${$t("command_palette.search_trigger")} ${searchShortcut}`)}
    onmouseleave={hideTip}
    onfocus={(e) => showTip(e, `${$t("command_palette.search_trigger")} ${searchShortcut}`)}
    onblur={hideTip}
  >
    <svg class="sidebar-search-icon" viewBox="0 0 20 20" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <circle cx="9" cy="9" r="5.5" />
      <path d="m13.5 13.5 3.5 3.5" />
    </svg>
    <span class="sidebar-search-label">{$t("command_palette.search_trigger")}</span>
    <kbd class="sidebar-search-kbd" dir="ltr">{searchShortcut}</kbd>
  </button>

  <div class="sidebar-navigation">
    <nav class="mac-nav-section" aria-label={$t("nav.section_primary")}>
      {#each mainRail as item (item.href)}
        {@render navLink(item)}
      {/each}
      {#if onShowTools}
        {@const title = $t("nav.show_tools")}
        <button
          type="button"
          class="mac-nav-item show-tools"
          aria-label={title}
          onclick={onShowTools}
          onmouseenter={(e) => showTip(e, title)}
          onmouseleave={hideTip}
          onfocus={(e) => showTip(e, title)}
          onblur={hideTip}
        >
          <SidebarGlyph icon="superpowers" size={18} active={false} />
          <span class="mac-nav-label">{title}</span>
        </button>
      {/if}
    </nav>
  </div>

  <div class="sidebar-utility">
    <NotificationBell sidebar collapsed={railCollapsed} />
    <nav class="mac-nav-section utility-nav" aria-label={$t("nav.section_app")}>
      {#each utilityRail as item (item.href)}
        {@render navLink(item)}
      {/each}
    </nav>
  </div>
</aside>

{#if tip}
  <div class="mac-rail-tip" role="tooltip" style:top="{tip.top}px" style:inset-inline-start="{tip.offset}px">{tip.text}</div>
{/if}

<style>
  .show-tools {
    width: 100%;
    border: 0;
    background: none;
    color: var(--text-muted);
    font: inherit;
    text-align: start;
    cursor: pointer;
  }

  .sidebar-brand-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-2) var(--space-2);
    flex-shrink: 0;
  }

  .sidebar-brand {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    color: var(--text);
    text-decoration: none;
    border-radius: var(--radius-sm);
    padding: 2px 4px 2px 2px;
  }

  .sidebar-brand:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .sidebar-brand-name {
    font-family: var(--font-display);
    font-size: var(--text-md);
    font-weight: var(--display-weight, 700);
    letter-spacing: var(--track-tight);
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .sidebar-collapse-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    color: var(--text-dim);
    flex-shrink: 0;
    transition: background var(--duration-fast) var(--ease-out), color var(--duration-fast) var(--ease-out);
  }

  @media (hover: hover) {
    .sidebar-collapse-icon:hover {
      background: var(--fill-1);
      color: var(--text);
    }
  }

  .sidebar-collapse-icon:focus-visible {
    outline: var(--focus-ring);
    outline-offset: -2px;
  }

  :global([dir="rtl"]) .sidebar-collapse-icon svg {
    transform: scaleX(-1);
  }

  .sidebar-search-btn {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    height: 34px;
    margin-block-end: var(--space-3);
    padding: 0 var(--space-2) 0 var(--space-3);
    border-radius: var(--radius-md);
    background: var(--surface);
    color: var(--text-dim);
    box-shadow: inset 0 0 0 var(--border-w, 1px) var(--content-border);
    font-size: var(--text-sm);
    text-align: start;
    cursor: pointer;
    flex-shrink: 0;
    transition:
      background var(--duration-fast) var(--ease-out),
      color var(--duration-fast) var(--ease-out),
      box-shadow var(--duration-fast) var(--ease-out);
  }

  @media (hover: hover) {
    .sidebar-search-btn:hover {
      background: var(--surface-hi);
      color: var(--text);
      box-shadow: inset 0 0 0 var(--border-w, 1px) var(--border-hi);
    }
  }

  .sidebar-search-btn:active {
    transform: scale(var(--btn-press-scale, 0.985));
  }

  .sidebar-search-btn:focus-visible {
    outline: var(--focus-ring);
    outline-offset: -2px;
  }

  .sidebar-search-icon {
    flex-shrink: 0;
    opacity: 0.85;
  }

  .sidebar-search-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sidebar-search-kbd {
    font-family: var(--font-mono);
    font-size: var(--text-caption);
    color: var(--text-muted);
    padding: 2px 5px;
    border-radius: var(--radius-xs);
    background: var(--fill-2);
    line-height: 1.2;
    flex-shrink: 0;
  }

  .sidebar-navigation {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    scrollbar-width: thin;
  }

  .sidebar-utility {
    margin-top: auto;
    padding-top: var(--space-2);
    border-top: var(--border-w, 1px) solid var(--separator, var(--content-border));
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex-shrink: 0;
  }

  .utility-nav {
    margin-bottom: 0;
  }

  .pinned-link {
    margin-inline-start: var(--space-2);
  }

  .collapsed .sidebar-brand-row {
    flex-direction: column;
    gap: var(--space-2);
    padding-inline: 0;
  }

  .collapsed .sidebar-brand-name,
  .collapsed .sidebar-search-label,
  .collapsed .sidebar-search-kbd {
    display: none;
  }

  .collapsed .sidebar-search-btn {
    justify-content: center;
    padding: 0;
    height: 36px;
  }

  .collapsed .pinned-link {
    margin-inline-start: 0;
  }

  .sidebar-drawer-spacer {
    width: 64px;
    min-width: 64px;
    flex-shrink: 0;
  }

  .sidebar-drawer {
    --sidebar-width: 232px;
    position: fixed;
    inset-block: 0;
    inset-inline-start: 0;
    z-index: 900;
    background: var(--shell-bg, var(--sidebar-bg));
    box-shadow: var(--elev-3);
  }

  .mac-rail-tip {
    position: fixed;
    z-index: 1000;
    transform: translateY(-50%);
    padding: 5px 9px;
    border-radius: var(--radius-sm);
    background: var(--popup-bg, var(--surface));
    color: var(--text);
    font-size: var(--text-sm);
    font-weight: 500;
    white-space: nowrap;
    pointer-events: none;
    box-shadow: var(--elev-2);
    animation: rail-tip-in 90ms var(--ease-out, ease-out);
  }

  @keyframes rail-tip-in {
    from {
      opacity: 0;
      transform: translate(-3px, -50%);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .mac-rail-tip {
      animation: none;
    }
  }

  :global(.mac-source-list) {
    overflow-y: hidden;
  }
</style>
