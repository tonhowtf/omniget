<script lang="ts">
  import { platformVisual } from "$lib/global/platform-visuals";

  let {
    id = null,
    name = "",
    size = 44,
    rounded = "lg",
  }: {
    id?: string | null;
    name?: string;
    size?: number;
    rounded?: "sm" | "md" | "lg" | "full";
  } = $props();

  let visual = $derived(platformVisual(id || name));
  let failed = $state(false);

  $effect(() => {
    void visual.logoSrc;
    failed = false;
  });

  let radius = $derived(
    rounded === "full"
      ? "9999px"
      : rounded === "sm"
        ? "6px"
        : rounded === "md"
          ? "9px"
          : `${Math.max(10, Math.round(size * 0.25))}px`,
  );
</script>

<span
  class="platform-logo"
  class:is-cover={visual.logoFit === "cover" && visual.logoSrc && !failed}
  data-surface={visual.logoSurface}
  style:--logo-size="{size}px"
  style:--logo-radius={radius}
  style:--brand={visual.color}
  aria-hidden={name ? undefined : "true"}
>
  {#if visual.logoSrc && !failed}
    <img
      src={visual.logoSrc}
      alt={name}
      width={size}
      height={size}
      loading="lazy"
      decoding="async"
      draggable="false"
      onerror={() => (failed = true)}
    />
  {:else}
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.9"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <!-- eslint-disable-next-line svelte/no-at-html-tags -->
      {@html visual.iconPaths}
    </svg>
  {/if}
</span>

<style>
  .platform-logo {
    position: relative;
    width: var(--logo-size);
    height: var(--logo-size);
    border-radius: var(--logo-radius);
    display: inline-grid;
    place-items: center;
    flex-shrink: 0;
    overflow: hidden;
    padding: calc(var(--logo-size) * 0.16);
    box-sizing: border-box;
    color: var(--brand);
    background: color-mix(in srgb, var(--brand) 12%, var(--surface-hi, var(--surface)));
    border: var(--hairline, 1px) solid color-mix(in srgb, var(--brand) 28%, var(--content-border));
    box-shadow: 0 2px 8px rgba(var(--shadow-ink, 0, 0, 0), 0.14);
    user-select: none;
  }

  .platform-logo[data-surface="dark"] {
    background: rgb(20 21 26);
    border-color: rgba(255, 255, 255, 0.12);
  }

  .platform-logo[data-surface="light"] {
    background: rgb(255 255 255);
    border-color: rgba(0, 0, 0, 0.1);
  }

  .platform-logo[data-surface="brand"] {
    background: var(--brand);
    border-color: rgba(255, 255, 255, 0.16);
  }

  .platform-logo.is-cover {
    padding: 0;
  }

  .platform-logo img {
    width: 100%;
    height: 100%;
    object-fit: contain;
    display: block;
  }

  .platform-logo.is-cover img {
    object-fit: cover;
  }

  .platform-logo svg {
    width: 66%;
    height: 66%;
  }
</style>
