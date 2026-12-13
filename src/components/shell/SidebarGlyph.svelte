<script lang="ts">
  interface Props {
    icon: string;
    size?: number;
    active?: boolean;
  }

  let { icon, size = 18, active = false }: Props = $props();

  let strokeWidth = $derived(active ? 1.9 : 1.65);
</script>

<svg
  class="sidebar-glyph"
  class:active
  viewBox="0 0 24 24"
  width={size}
  height={size}
  fill="none"
  stroke="currentColor"
  stroke-width={strokeWidth}
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  {#if icon === "home"}
    <path d="M3.5 10.5 12 3.5l8.5 7" />
    <path d="M6 9.2v9.8a1.5 1.5 0 0 0 1.5 1.5h9a1.5 1.5 0 0 0 1.5-1.5V9.2" />
    <path d="M10 20.5v-5.5a2 2 0 0 1 4 0v5.5" />
  {:else if icon === "downloads"}
    <path d="M12 4v11.5" />
    <path d="m7.5 11.2 4.5 4.5 4.5-4.5" />
    <path d="M4.5 17.5v1.5a1.5 1.5 0 0 0 1.5 1.5h12a1.5 1.5 0 0 0 1.5-1.5v-1.5" />
  {:else if icon === "global"}
    <path d="M2.5 8.5 12 4l9.5 4.5L12 13 2.5 8.5Z" />
    <path d="M6.5 10.6V16c0 1.5 2.5 3 5.5 3s5.5-1.5 5.5-3v-5.4" />
    <path d="M20.5 9v5.5" />
  {:else if icon === "superpowers"}
    <rect x="3.5" y="3.5" width="7" height="7" rx="1.6" />
    <rect x="13.5" y="3.5" width="7" height="7" rx="1.6" />
    <rect x="3.5" y="13.5" width="7" height="7" rx="1.6" />
    <rect x="13.5" y="13.5" width="7" height="7" rx="1.6" />
  {:else if icon === "world"}
    <rect x="3.5" y="4.5" width="17" height="15" rx="2.2" />
    <path d="m8 10 2.5 2.2L8 14.5" />
    <path d="M13 14.5h3.5" />
  {:else if icon === "settings"}
    <circle cx="12" cy="12" r="3" />
    <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.08a1.65 1.65 0 0 0 .92-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.08a1.65 1.65 0 0 0 1.51.92H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z" />
  {:else if icon === "community"}
    <path d="M16 20v-1.5a3.5 3.5 0 0 0-3.5-3.5h-5A3.5 3.5 0 0 0 4 18.5V20" />
    <circle cx="10" cy="8.5" r="3" />
    <path d="M20 20v-1.5a3.5 3.5 0 0 0-2.5-3.35" />
    <path d="M15.5 5.65a3 3 0 0 1 0 5.7" />
  {:else if icon === "youtube" || icon === "video"}
    <rect x="3" y="5.5" width="18" height="13" rx="2.5" />
    <polygon points="10.2 9.2 15.6 12 10.2 14.8" />
  {:else if icon === "music"}
    <path d="M9 18V6.5l10-2V16" />
    <circle cx="6.5" cy="18" r="2.5" />
    <circle cx="16.5" cy="16" r="2.5" />
  {:else if icon === "phonechat" || icon === "guildchat" || icon === "telegram"}
    <path d="M20 11.5a7.5 7.5 0 0 1-11.2 6.5L4 19.5l1.5-4.3A7.5 7.5 0 1 1 20 11.5Z" />
  {:else if icon === "pdf" || icon === "read" || icon === "scrape"}
    <path d="M6.5 3.5h8l4 4v13a1.5 1.5 0 0 1-1.5 1.5h-10.5A1.5 1.5 0 0 1 5 20.5v-15.5A1.5 1.5 0 0 1 6.5 3.5Z" />
    <path d="M14.5 3.5v4h4" />
    <path d="M8.5 12.5h7M8.5 16h5" />
  {:else if icon === "washmybelly"}
    <path d="M12 3.5 5 6.5v5.5c0 4.2 3 7.5 7 8.5 4-1 7-4.3 7-8.5V6.5l-7-3Z" />
    <path d="m9 12 2 2 4-4" />
  {:else if icon === "devtools" || icon === "codehub" || icon === "api" || icon === "pack"}
    <path d="m8 9-3.5 3L8 15" />
    <path d="m16 9 3.5 3-3.5 3" />
    <path d="m13.5 6.5-3 11" />
  {:else}
    <circle cx="12" cy="12" r="7.5" />
    <path d="M12 8.5v7M8.5 12h7" />
  {/if}
</svg>

<style>
  .sidebar-glyph {
    flex-shrink: 0;
    color: var(--text-muted);
    transition: color var(--duration-fast) var(--ease-out);
  }

  .sidebar-glyph.active {
    color: currentColor;
  }
</style>
