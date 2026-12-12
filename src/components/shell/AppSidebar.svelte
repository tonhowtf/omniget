<script lang="ts">
  import { onDestroy } from "svelte";
  import { page } from "$app/state";
  import { t } from "$lib/i18n";
  import NavIcon from "#components/shell/NavIcon.svelte";
  import Avatar from "#components/omni/Avatar.svelte";
  import { getProfile, loadProfile } from "$lib/stores/profile-store.svelte";
  import { activeNavHref, type NavItem, usesSidebarDrawer } from "$lib/nav-config";
  import { isMac } from "$lib/platform";

  interface Props {
    primaryNav?: NavItem[];
    appNav?: NavItem[];
    badgeLabel?: string;
    badgeCount?: number;
    collapsed?: boolean;
    onToggleCollapsed?: () => void;
  }

  let {
    primaryNav = [],
    appNav = [],
    badgeLabel = "",
    badgeCount = 0,
    collapsed = false,
    onToggleCollapsed,
  }: Props = $props();

  const shortcutLabel = isMac() ? "⌃⌘S" : "Ctrl+Shift+S";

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


  loadProfile();
  let profile = $derived(getProfile());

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
    <NavIcon icon={item.icon} size={railCollapsed ? 30 : 26} {active} />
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

  <div class="sidebar-navigation">
  <nav class="mac-nav-section" aria-label={$t("nav.section_primary")}>
    {#each primaryNav as item (item.href)}
      {@render navLink(item)}
    {/each}
  </nav>

  <nav class="mac-nav-section" aria-label={$t("nav.section_app")}>
    <div class="mac-nav-section-header">{$t("nav.section_app")}</div>
    {#each appNav as item (item.href)}
      {@render navLink(item)}
    {/each}
  </nav>

  </div>
  <button
    type="button"
    class="mac-sidebar-collapse"
    bind:this={collapseButton}
    onclick={onToggle}
    aria-label={railCollapsed ? $t("nav.expand_sidebar") : $t("nav.collapse_sidebar")}
    aria-keyshortcuts={isMac() ? "Control+Meta+S" : "Control+Shift+S"}
    aria-expanded={!railCollapsed}
    onmouseenter={(e) => showTip(e, `${$t("nav.expand_sidebar")} ${shortcutLabel}`)}
    onmouseleave={hideTip}
    onfocus={(e) => showTip(e, `${$t("nav.expand_sidebar")} ${shortcutLabel}`)}
    onblur={hideTip}
  >
    <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <rect x="2.5" y="3.5" width="15" height="13" rx="3" />
      <path d="M7.5 3.5v13" />
      {#if railCollapsed}
        <path d="M11 8l2 2-2 2" />
      {:else}
        <path d="M13 8l-2 2 2 2" />
      {/if}
    </svg>
    <span class="mac-sidebar-collapse-label">{$t("nav.collapse_sidebar")}</span>
    <kbd class="mac-sidebar-collapse-kbd" dir="ltr">{shortcutLabel}</kbd>
  </button>
  {#if profile}
    <a class="mac-sidebar-profile" href="/settings?tab=general&section=profile" title={$t("omni.sidebar_profile")}
      aria-label={`${profile.nickname} · ${$t("omni.sidebar_profile")}`}>
      <Avatar tint={profile.skin?.tint} size={30} compact animate="never" />
      <span class="profile-copy"><span class="mac-sidebar-profile-nick">{profile.nickname}</span><small>{$t("profile.sidebar_sub")}</small></span>
    </a>
  {/if}
</aside>

{#if tip}
  <div class="mac-rail-tip" role="tooltip" style:top="{tip.top}px" style:inset-inline-start="{tip.offset}px">{tip.text}</div>
{/if}

<style>
  .mac-sidebar-collapse {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-height: 32px;
    margin-top: var(--space-2);
    padding: var(--space-1) var(--space-2);
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-dim);
    font: inherit;
    font-size: var(--text-sm);
    cursor: pointer;
    flex-shrink: 0;
  }
  .mac-sidebar-collapse:hover { background: var(--fill-1); color: var(--text); }
  .mac-sidebar-collapse:focus-visible { outline: var(--focus-ring); outline-offset: -2px; }
  .mac-sidebar-collapse svg { flex-shrink: 0; }
  :global([dir="rtl"]) .mac-sidebar-collapse svg { transform: scaleX(-1); }
  .mac-sidebar-collapse-label { flex: 1; text-align: start; line-height: 1.25; overflow-wrap: anywhere; }
  .mac-sidebar-collapse-kbd {
    font: inherit;
    font-size: var(--text-xs);
    color: var(--text-muted);
    padding: 1px 5px;
    border-radius: var(--radius-xs);
    background: var(--fill-2);
  }
  .sidebar-drawer-spacer { width: 64px; min-width: 64px; flex-shrink: 0; }
  .sidebar-drawer {
    --sidebar-width: 224px;
    position: fixed;
    inset-block: 0;
    inset-inline-start: 0;
    z-index: 900;
    background: var(--surface);
    box-shadow: 0 8px 28px rgba(var(--shadow-ink), 0.28);
  }
  .collapsed .mac-sidebar-collapse { justify-content: center; padding: 0; }
  .collapsed .mac-sidebar-collapse-label,
  .collapsed .mac-sidebar-collapse-kbd { display: none; }
  .collapsed .mac-sidebar-profile { justify-content: center; padding-inline: 0; }
  .collapsed .profile-copy { display: none; }

  .mac-rail-tip {
    position: fixed;
    z-index: 1000;
    transform: translateY(-50%);
    padding: 5px 9px;
    border-radius: 6px;
    background: var(--surface);
    color: var(--text);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    pointer-events: none;
    box-shadow: 0 4px 14px rgba(var(--shadow-ink), 0.28), inset 0 0 0 0.5px var(--content-border);
    animation: rail-tip-in 90ms var(--ease-out, ease-out);
  }
  @keyframes rail-tip-in { from { opacity: 0; transform: translate(-3px, -50%); } }
  @media (prefers-reduced-motion: reduce) { .mac-rail-tip { animation: none; } }

  .sidebar-navigation { flex: 1; min-height: 0; overflow-y: auto; scrollbar-width: thin; }
  :global(.mac-source-list) { overflow-y: hidden; }
  .pinned-link { margin-inline-start: var(--space-3); }
  .collapsed .pinned-link { margin-inline-start: 0; }
  .profile-copy small { display: block; font-size: 11px; line-height: 1.3; color: var(--text-muted); }
  .profile-copy { display: flex; flex-direction: column; min-width: 0; }
  .mac-sidebar-profile { min-height: 44px; box-sizing: border-box; }

  .mac-sidebar-profile {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-2);
    padding: var(--space-2) var(--space-2);
    border-top: var(--hairline) solid var(--separator, var(--content-border));
    border-radius: var(--radius-md);
    color: var(--text);
    text-decoration: none;
    min-width: 0;
    transition: background var(--duration-fast) var(--ease-out);
  }

  .mac-sidebar-profile:hover {
    background: var(--fill-1);
    color: var(--text);
  }

  .mac-sidebar-profile-nick {
    font-size: var(--text-sm);
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mac-sidebar-profile:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }
</style>
