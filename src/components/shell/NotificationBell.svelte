<script lang="ts">
  import { t, locale as i18nLocale } from "$lib/i18n";
  import { get } from "svelte/store";
  import timeAgo from "$lib/time-ago";
  import LoopMascot from "#components/mascot/LoopMascot.svelte";
  import {
    getNotificationHistory,
    getUnreadNotificationCount,
    clearNotificationHistory,
    removeNotificationHistoryItem,
    setNotificationCenterOpen,
    type ToastAction,
  } from "$lib/stores/toast-store.svelte";

  interface Props {
    sidebar?: boolean;
    collapsed?: boolean;
  }

  let { sidebar = false, collapsed = false }: Props = $props();

  let open = $state(false);
  let anchorEl = $state<HTMLDivElement | null>(null);

  let items = $derived(getNotificationHistory());
  let unread = $derived(getUnreadNotificationCount());

  function toggle() {
    open = !open;
    setNotificationCenterOpen(open);
  }

  function close() {
    open = false;
    setNotificationCenterOpen(false);
  }

  function formatTime(ms: number): string {
    const loc = get(i18nLocale) || "en";
    return timeAgo(ms, loc.startsWith("pt") ? "pt" : "en");
  }

  async function runAction(action: ToastAction) {
    close();
    try {
      await action.onClick();
    } catch {}
  }

  $effect(() => {
    if (!open) return;
    const onPointerDown = (e: PointerEvent) => {
      if (anchorEl && !anchorEl.contains(e.target as Node)) close();
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    document.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
      setNotificationCenterOpen(false);
    };
  });
</script>

<div class="notif-anchor" class:sidebar-anchor={sidebar} bind:this={anchorEl}>
  <button
    type="button"
    class={sidebar ? "mac-nav-item notif-sidebar-btn" : "mac-toolbar-btn notif-btn"}
    class:active={open}
    onclick={toggle}
    aria-label={$t("notifications.button_label") as string}
    aria-expanded={open}
    aria-haspopup="dialog"
    title={collapsed ? ($t("notifications.button_label") as string) : undefined}
  >
    <svg class="notif-bell-icon" viewBox="0 0 24 24" width={sidebar ? 18 : 16} height={sidebar ? 18 : 16} fill="none" stroke="currentColor" stroke-width={sidebar ? 1.65 : 1.8} stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M18 8A6 6 0 0 0 6 8c0 7-3 9-3 9h18s-3-2-3-9" />
      <path d="M13.73 21a2 2 0 0 1-3.46 0" />
    </svg>
    {#if sidebar}
      <span class="mac-nav-label">{$t("shell.notifications")}</span>
      {#if unread > 0}
        <span class="mac-nav-badge live" aria-hidden="true">{unread > 9 ? "9+" : unread}</span>
      {/if}
    {:else if unread > 0}
      <span class="notif-badge" aria-hidden="true">{unread > 9 ? "9+" : unread}</span>
    {/if}
  </button>

  {#if open}
    <div
      class="notif-popover"
      class:from-sidebar={sidebar}
      role="dialog"
      aria-label={$t("notifications.title") as string}
    >
      <header class="notif-head">
        <div class="notif-head-title">
          <h2>{$t("notifications.title")}</h2>
          {#if items.length > 0}
            <span class="notif-count">{items.length}</span>
          {/if}
        </div>
        {#if items.length > 0}
          <button
            type="button"
            class="notif-clear-btn"
            onclick={() => clearNotificationHistory()}
          >
            {$t("notifications.clear_all")}
          </button>
        {/if}
      </header>

      {#if items.length === 0}
        <div class="notif-empty">
          <LoopMascot variant="idle" size={56} />
          <p class="notif-empty-title">{$t("notifications.empty_title")}</p>
          <p class="notif-empty-hint">{$t("notifications.empty_hint")}</p>
        </div>
      {:else}
        <ul class="notif-list">
          {#each items as entry (entry.id)}
            <li class="notif-item" data-type={entry.type}>
              <img
                class="notif-item-sticker"
                src={`/icons/notifications/${entry.type}.webp`}
                alt=""
                width="32"
                height="32"
                decoding="async"
                draggable="false"
              />
              <div class="notif-item-body">
                <div class="notif-item-top">
                  {#if entry.title}
                    <span class="notif-item-title">{entry.title}</span>
                  {/if}
                  <span class="notif-item-time">{formatTime(entry.createdAt)}</span>
                </div>
                <p class="notif-item-msg">{entry.message}</p>
                {#if entry.actions && entry.actions.length > 0}
                  <div class="notif-item-actions">
                    {#each entry.actions as action, idx (`${entry.id}-a-${idx}`)}
                      <button
                        type="button"
                        class="notif-pill"
                        class:notif-pill--primary={action.primary}
                        onclick={() => void runAction(action)}
                      >
                        {action.label}
                      </button>
                    {/each}
                  </div>
                {/if}
              </div>
              <button
                type="button"
                class="notif-item-remove"
                onclick={() => removeNotificationHistoryItem(entry.id)}
                aria-label={$t("common.close") as string}
              >
                <svg viewBox="0 0 24 24" width="11" height="11" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M18 6L6 18M6 6l12 12" />
                </svg>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
</div>

<style>
  .notif-anchor {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .notif-anchor.sidebar-anchor {
    display: flex;
    width: 100%;
  }

  .notif-sidebar-btn {
    width: 100%;
    border: none;
    background: transparent;
    cursor: pointer;
    text-align: start;
  }

  .notif-bell-icon {
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .notif-sidebar-btn.active .notif-bell-icon {
    color: currentColor;
  }

  .notif-popover.from-sidebar {
    top: auto;
    bottom: calc(100% + 8px);
    inset-inline-end: auto;
    inset-inline-start: 0;
  }

  .notif-btn {
    position: relative;
  }

  .notif-badge {
    position: absolute;
    top: 2px;
    inset-inline-end: 2px;
    min-width: 14px;
    height: 14px;
    padding: 0 3px;
    border-radius: var(--radius-full);
    background: var(--accent);
    color: var(--on-accent);
    font-size: 9px;
    font-weight: 700;
    line-height: 14px;
    text-align: center;
    box-shadow: 0 0 0 1.5px var(--primary);
    pointer-events: none;
  }

  .notif-popover {
    position: absolute;
    top: calc(100% + 8px);
    inset-inline-end: 0;
    width: min(368px, calc(100vw - 24px));
    max-height: min(460px, 72vh);
    display: flex;
    flex-direction: column;
    background: var(--material-thick, var(--popup-bg));
    backdrop-filter: var(--material-blur, blur(24px));
    -webkit-backdrop-filter: var(--material-blur, blur(24px));
    border: var(--hairline, 1px) solid var(--content-border);
    border-radius: var(--radius-xl);
    box-shadow: var(--elev-3, var(--elev-2));
    overflow: hidden;
    z-index: 9500;
    animation: popover-in var(--duration-fast) var(--ease-out);
  }

  @keyframes popover-in {
    from { opacity: 0; transform: translateY(-6px) scale(0.98); }
    to   { opacity: 1; transform: translateY(0) scale(1); }
  }

  .notif-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-3) var(--space-2);
    border-bottom: var(--hairline, 1px) solid var(--content-border);
  }

  .notif-head-title {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .notif-head h2 {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-base);
    font-weight: 600;
    color: var(--text);
  }

  .notif-count {
    font-size: var(--text-caption);
    font-weight: 600;
    padding: 1px 6px;
    border-radius: var(--radius-full);
    background: var(--fill-2);
    color: var(--text-dim);
  }

  .notif-clear-btn {
    border: none;
    background: transparent;
    color: var(--accent-text);
    font-family: inherit;
    font-size: var(--text-xs);
    font-weight: 500;
    padding: 3px 8px;
    border-radius: var(--radius-sm);
    cursor: pointer;
  }

  @media (hover: hover) {
    .notif-clear-btn:hover {
      background: var(--fill-2);
    }
  }

  .notif-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: var(--space-1);
    padding: var(--space-6) var(--space-4);
  }

  .notif-empty-title {
    margin: 0;
    font-size: var(--text-base);
    font-weight: 600;
    color: var(--text);
  }

  .notif-empty-hint {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--text-dim);
    max-width: 240px;
  }

  .notif-list {
    list-style: none;
    margin: 0;
    padding: var(--space-2);
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .notif-item {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
    padding: 8px 10px;
    border-radius: var(--radius-lg);
    transition: background var(--duration-fast) var(--ease-out);
  }

  @media (hover: hover) {
    .notif-item:hover {
      background: var(--fill-2);
    }
  }

  .notif-item-sticker {
    width: 32px;
    height: 32px;
    object-fit: contain;
    flex-shrink: 0;
  }

  .notif-item-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .notif-item-top {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 6px;
  }

  .notif-item-title {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .notif-item-time {
    font-size: var(--text-caption);
    color: var(--text-dim);
    flex-shrink: 0;
    margin-inline-start: auto;
  }

  .notif-item-msg {
    margin: 0;
    font-size: var(--text-xs);
    line-height: 1.4;
    color: var(--text-dim);
    overflow-wrap: anywhere;
    display: -webkit-box;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .notif-item-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-top: 4px;
  }

  .notif-pill {
    height: 22px;
    padding: 0 8px;
    border-radius: var(--radius-full);
    border: var(--hairline, 1px) solid var(--content-border);
    background: var(--surface);
    color: var(--text);
    font-family: inherit;
    font-size: var(--text-caption);
    font-weight: 600;
    cursor: pointer;
  }

  .notif-pill--primary {
    background: color-mix(in srgb, var(--accent) 20%, var(--surface));
    border-color: color-mix(in srgb, var(--accent) 42%, transparent);
  }

  .notif-item-remove {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    border: none;
    border-radius: var(--radius-full);
    background: transparent;
    color: var(--text-dim);
    cursor: pointer;
    flex-shrink: 0;
    opacity: 0.65;
  }

  @media (hover: hover) {
    .notif-item-remove:hover {
      opacity: 1;
      background: var(--fill-3);
      color: var(--text);
    }
  }
</style>
