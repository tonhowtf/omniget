<script lang="ts">
  import { onMount } from "svelte";
  import {
    getToasts,
    registerModalToastHost,
    dismissToast,
    pauseToast,
    resumeToast,
    isNotificationCenterOpen,
    type ToastAction,
    type ToastItem,
    type ToastType,
  } from "$lib/stores/toast-store.svelte";
  import { t } from "$lib/i18n";

  let { modal = false }: { modal?: boolean } = $props();
  const host = Symbol();
  onMount(() => modal ? registerModalToastHost(host) : undefined);
  let toasts = $derived(getToasts(modal ? host : undefined));
  let centerOpen = $derived(isNotificationCenterOpen());

  function stickerSrc(type: ToastType): string {
    return `/icons/notifications/${type}.webp`;
  }

  async function runAction(id: number, action: ToastAction) {
    dismissToast(id);
    try {
      await action.onClick();
    } catch {}
  }
</script>

{#snippet messages(items: ToastItem[])}
  {#if !centerOpen}
    {#each items as toast (toast.id)}
      <div
        class="toast"
        style:order={toast.id}
        data-type={toast.type}
        class:closing={toast.closing}
        class:paused={toast.paused}
        role="group"
        onmouseenter={() => pauseToast(toast.id)}
        onmouseleave={() => resumeToast(toast.id)}
        onfocusin={() => pauseToast(toast.id)}
        onfocusout={() => resumeToast(toast.id)}
      >
        <div class="toast-glow" aria-hidden="true"></div>

        <div class="toast-sticker-wrap" aria-hidden="true">
          <img
            class="toast-sticker"
            src={stickerSrc(toast.type)}
            alt=""
            width="44"
            height="44"
            decoding="async"
            draggable="false"
          />
        </div>

        <div class="toast-content">
          {#if toast.title}
            <div class="toast-title">{toast.title}</div>
          {/if}
          <div class="toast-message" class:toast-message--sub={!!toast.title}>{toast.message}</div>
          {#if toast.actions && toast.actions.length > 0}
            <div class="toast-actions">
              {#each toast.actions as action, idx (`${toast.id}-${idx}`)}
                <button
                  type="button"
                  class="toast-action-btn"
                  class:toast-action-btn--primary={action.primary}
                  onclick={() => void runAction(toast.id, action)}
                >
                  {action.label}
                </button>
              {/each}
            </div>
          {/if}
        </div>

        {#if toast.thumbnail}
          <img
            class="toast-thumb"
            src={toast.thumbnail}
            alt=""
            width="42"
            height="42"
            loading="lazy"
            decoding="async"
            onerror={(e) => { (e.currentTarget as HTMLImageElement).style.display = "none"; }}
          />
        {/if}

        <button
          type="button"
          class="toast-close"
          onclick={() => dismissToast(toast.id)}
          aria-label={$t("common.close") as string}
        >
          <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M18 6L6 18M6 6l12 12" />
          </svg>
        </button>

        {#if toast.durationMs > 0}
          <div class="toast-timer-track" aria-hidden="true">
            <div
              class="toast-timer-fill"
              style:animation-duration="{toast.durationMs}ms"
            ></div>
          </div>
        {/if}
      </div>
    {/each}
  {/if}
{/snippet}

<div class="toast-container" class:modal>
  <div class="toast-live" aria-live="polite" aria-atomic="false">
    {@render messages(toasts.filter((toast) => toast.type !== "error"))}
  </div>
  <div class="toast-live" aria-live="assertive" aria-atomic="false">
    {@render messages(toasts.filter((toast) => toast.type === "error"))}
  </div>
</div>

<style>
  .toast-container {
    position: fixed;
    top: calc(var(--titlebar-height, 44px) + var(--space-2));
    inset-inline-end: calc(var(--pane-inset, 8px) + var(--space-3));
    z-index: 9999;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    pointer-events: none;
    width: min(392px, calc(100vw - 24px));
  }

  .toast-container.modal {
    top: var(--space-2);
    inset-inline-start: var(--space-3);
    inset-inline-end: auto;
    width: min(336px, calc(100vw - 24px));
  }

  .toast-live {
    display: contents;
  }

  .toast {
    --toast-accent: var(--blue);
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 10px 12px 12px 10px;
    background: var(--material-thick, var(--popup-bg));
    backdrop-filter: var(--material-blur, blur(24px));
    -webkit-backdrop-filter: var(--material-blur, blur(24px));
    border: var(--hairline, 1px) solid color-mix(in srgb, var(--toast-accent) 28%, var(--content-border));
    border-radius: var(--radius-xl, 16px);
    box-shadow:
      var(--elev-2),
      0 1px 0 inset color-mix(in srgb, var(--scheme-overlay, white) 8%, transparent);
    pointer-events: auto;
    overflow: hidden;
    animation: toast-in var(--duration-bounce) var(--ease-spring);
    transform-origin: top right;
  }

  :global([dir="rtl"]) .toast {
    transform-origin: top left;
  }

  .toast[data-type="success"] { --toast-accent: var(--success); }
  .toast[data-type="error"]   { --toast-accent: var(--error); }
  .toast[data-type="warning"] { --toast-accent: var(--warning); }
  .toast[data-type="info"]    { --toast-accent: var(--blue); }

  .toast.closing {
    animation: toast-out var(--duration-base) var(--ease-out) forwards;
  }

  .toast-glow {
    position: absolute;
    inset: 0;
    pointer-events: none;
    background: radial-gradient(
      140px circle at 28px 50%,
      color-mix(in srgb, var(--toast-accent) 16%, transparent),
      transparent 72%
    );
  }

  :global([dir="rtl"]) .toast-glow {
    background: radial-gradient(
      140px circle at calc(100% - 28px) 50%,
      color-mix(in srgb, var(--toast-accent) 16%, transparent),
      transparent 72%
    );
  }

  .toast-sticker-wrap {
    position: relative;
    z-index: 1;
    width: 44px;
    height: 44px;
    flex-shrink: 0;
    display: grid;
    place-items: center;
  }

  .toast-sticker {
    width: 44px;
    height: 44px;
    object-fit: contain;
    display: block;
    filter: drop-shadow(0 3px 6px rgba(var(--shadow-ink, 0, 0, 0), 0.24));
    animation: sticker-pop 380ms var(--ease-spring);
    user-select: none;
  }

  .toast-content {
    position: relative;
    z-index: 1;
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .toast-title {
    font-family: var(--font-display);
    font-size: var(--text-base);
    font-weight: 600;
    line-height: var(--leading-sm);
    letter-spacing: var(--track-snug);
    color: var(--text);
    overflow-wrap: anywhere;
  }

  .toast-message {
    font-size: var(--text-base);
    font-weight: 500;
    line-height: var(--leading-base);
    color: var(--text);
    overflow-wrap: anywhere;
    display: -webkit-box;
    line-clamp: 3;
    -webkit-line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .toast-message--sub {
    font-size: var(--text-sm);
    font-weight: 400;
    color: var(--text-dim);
  }

  .toast-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 6px;
  }

  .toast-action-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: 24px;
    padding: 0 10px;
    border-radius: var(--radius-full);
    border: var(--hairline, 1px) solid var(--content-border);
    background: var(--fill-2);
    color: var(--text);
    font-family: inherit;
    font-size: var(--text-xs);
    font-weight: 600;
    cursor: pointer;
    transition: background var(--duration-fast) var(--ease-out), border-color var(--duration-fast) var(--ease-out);
  }

  .toast-action-btn--primary {
    background: color-mix(in srgb, var(--toast-accent) 22%, var(--surface));
    border-color: color-mix(in srgb, var(--toast-accent) 44%, transparent);
    color: var(--text);
  }

  @media (hover: hover) {
    .toast-action-btn:hover {
      background: var(--fill-3);
    }

    .toast-action-btn--primary:hover {
      background: color-mix(in srgb, var(--toast-accent) 32%, var(--surface));
    }
  }

  .toast-action-btn:focus-visible {
    outline: var(--focus-ring);
    outline-offset: 1px;
  }

  .toast-thumb {
    position: relative;
    z-index: 1;
    width: 42px;
    height: 42px;
    border-radius: var(--radius-md);
    object-fit: cover;
    flex-shrink: 0;
    border: var(--hairline, 1px) solid var(--content-border);
    background: var(--surface);
  }

  .toast-close {
    position: relative;
    z-index: 1;
    align-self: flex-start;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    flex-shrink: 0;
    border: none;
    border-radius: var(--radius-full);
    background: transparent;
    color: var(--text-dim);
    cursor: pointer;
    padding: 0;
    transition: background var(--duration-fast) var(--ease-out), color var(--duration-fast) var(--ease-out);
  }

  @media (hover: hover) {
    .toast-close:hover {
      background: var(--fill-2);
      color: var(--text);
    }
  }

  .toast-close:focus-visible {
    outline: var(--focus-ring);
    outline-offset: 1px;
  }

  .toast-timer-track {
    position: absolute;
    left: 12px;
    right: 12px;
    bottom: 0;
    height: 2px;
    border-radius: var(--radius-full);
    background: color-mix(in srgb, var(--toast-accent) 14%, transparent);
    overflow: hidden;
  }

  .toast-timer-fill {
    height: 100%;
    width: 100%;
    background: var(--toast-accent);
    transform-origin: left center;
    animation-name: toast-timer;
    animation-timing-function: linear;
    animation-fill-mode: forwards;
  }

  :global([dir="rtl"]) .toast-timer-fill {
    transform-origin: right center;
  }

  .toast.paused .toast-timer-fill {
    animation-play-state: paused;
  }

  @keyframes toast-in {
    from {
      opacity: 0;
      transform: translateX(18px) scale(0.95);
    }
    to {
      opacity: 1;
      transform: translateX(0) scale(1);
    }
  }

  @keyframes toast-out {
    from { opacity: 1; transform: translateX(0) scale(1); }
    to   { opacity: 0; transform: translateX(14px) scale(0.97); }
  }

  @keyframes sticker-pop {
    from { opacity: 0; transform: scale(0.76) rotate(-6deg); }
    to   { opacity: 1; transform: scale(1) rotate(0deg); }
  }

  @keyframes toast-timer {
    from { transform: scaleX(1); }
    to   { transform: scaleX(0); }
  }

  @media (prefers-reduced-motion: reduce) {
    .toast {
      animation: toast-fade-in var(--duration-base) ease-out;
    }
    .toast.closing {
      animation: toast-fade-out var(--duration-base) ease-out forwards;
    }
    .toast-sticker {
      animation: none;
    }
    @keyframes toast-fade-in {
      from { opacity: 0; }
      to   { opacity: 1; }
    }
    @keyframes toast-fade-out {
      from { opacity: 1; }
      to   { opacity: 0; }
    }
  }

  :global([data-reduce-motion="true"]) .toast,
  :global([data-reduce-motion="true"]) .toast-sticker {
    animation-duration: 0.01ms;
  }

  @media (forced-colors: active) {
    .toast {
      border: 1px solid ButtonText;
    }
  }
</style>
