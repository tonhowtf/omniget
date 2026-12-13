<script lang="ts">
  export type LoopVariant =
    | "idle"
    | "analyzing"
    | "drop"
    | "success"
    | "error"
    | "unsupported"
    | "complete"
    | "amazed"
    | "stalled"
    | "mark";

  interface Props {
    variant?: LoopVariant;
    size?: number;
    bubbleText?: string | null;
    celebrate?: boolean;
    interactive?: boolean;
    alt?: string;
    class?: string;
    onclick?: () => void;
  }

  let {
    variant = "idle",
    size = 96,
    bubbleText = null,
    celebrate = false,
    interactive = false,
    alt = "",
    class: className = "",
    onclick,
  }: Props = $props();

  const HOME_VARIANTS = new Set<LoopVariant>([
    "idle",
    "analyzing",
    "drop",
    "success",
    "error",
    "unsupported",
  ]);

  let asset = $derived.by(() => {
    if (HOME_VARIANTS.has(variant)) {
      return {
        src: `/mascot/home/${variant}.webp`,
        srcset: `/mascot/home/${variant}.webp 1x, /mascot/home/${variant}@2x.webp 2x`,
      };
    }
    if (variant === "mark") {
      if (size > 96) {
        return { src: "/mascot/loop-512.webp", srcset: undefined };
      }
      return {
        src: "/mascot/loop-mark-64.webp",
        srcset: "/mascot/loop-mark-64.webp 1x, /mascot/loop-mark-128.webp 2x",
      };
    }
    return { src: `/mascot/${variant}.webp`, srcset: undefined };
  });

  let clickable = $derived(Boolean(interactive || onclick));
</script>

{#if clickable}
  <button
    type="button"
    class="loop-mascot loop-interactive {className}"
    class:loop-celebrate={celebrate}
    style:--loop-size="{size}px"
    aria-label={alt || "Loop"}
    {onclick}
  >
    {#if bubbleText}
      <span class="loop-bubble" role="status">{bubbleText}</span>
    {/if}
    {#key asset.src}
      <img
        class="loop-img"
        src={asset.src}
        srcset={asset.srcset}
        width={size}
        height={size}
        alt=""
        decoding="async"
        draggable="false"
      />
    {/key}
  </button>
{:else}
  <div
    class="loop-mascot {className}"
    class:loop-celebrate={celebrate}
    style:--loop-size="{size}px"
    aria-hidden={alt ? undefined : "true"}
  >
    {#if bubbleText}
      <span class="loop-bubble" role="status">{bubbleText}</span>
    {/if}
    {#key asset.src}
      <img
        class="loop-img"
        src={asset.src}
        srcset={asset.srcset}
        width={size}
        height={size}
        {alt}
        decoding="async"
        draggable="false"
      />
    {/key}
  </div>
{/if}

<style>
  .loop-mascot {
    position: relative;
    display: inline-flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    line-height: 0;
    user-select: none;
  }

  .loop-interactive {
    all: unset;
    position: relative;
    display: inline-flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    line-height: 0;
    cursor: pointer;
    border-radius: var(--radius-md);
  }

  .loop-interactive:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .loop-img {
    width: var(--loop-size, 96px);
    height: var(--loop-size, 96px);
    object-fit: contain;
    filter: var(--mascot-shadow, drop-shadow(0 4px 12px rgba(0, 0, 0, 0.14)));
    animation: loop-enter var(--duration-base, 180ms) var(--ease-out, ease-out) both;
    transition: transform var(--duration-fast, 120ms) var(--ease-out, ease-out);
  }

  @media (hover: hover) {
    .loop-interactive:hover .loop-img {
      transform: scale(1.04) rotate(-2deg);
    }
  }

  .loop-interactive:active .loop-img {
    transform: scale(var(--btn-press-scale, 0.97));
  }

  .loop-celebrate .loop-img {
    animation: loop-pop 420ms var(--ease-out, ease-out) 1 both;
  }

  .loop-bubble {
    margin-block-end: var(--space-2);
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-full);
    background: var(--surface-hi, var(--surface));
    border: var(--border-w, 1px) solid var(--border-subtle, var(--border));
    box-shadow: var(--elev-1);
    color: var(--text);
    font-family: var(--font-body);
    font-size: var(--text-xs);
    font-weight: 500;
    line-height: var(--leading-xs, 1.35);
    white-space: nowrap;
  }

  @keyframes loop-enter {
    from {
      opacity: 0.72;
      transform: scale(0.96);
    }
    to {
      opacity: 1;
      transform: scale(1);
    }
  }

  @keyframes loop-pop {
    0% {
      transform: scale(0.92);
    }
    55% {
      transform: scale(1.07);
    }
    100% {
      transform: scale(1);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .loop-img,
    .loop-celebrate .loop-img {
      animation: none;
      transition: none;
    }
  }

  :global([data-reduce-motion="true"]) .loop-img,
  :global([data-reduce-motion="true"]) .loop-celebrate .loop-img {
    animation: none;
    transition: none;
  }
</style>
