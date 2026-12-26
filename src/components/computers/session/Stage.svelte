<script lang="ts">
  import { t } from "$lib/i18n";
  import { fitted, place, scroll, shaped } from "$lib/computers/pointer";
  import type { Remote } from "$lib/computers/session.svelte";

  let { remote, canvas = $bindable() }: { remote: Remote; canvas?: HTMLCanvasElement } = $props();

  const DOT =
    "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='16' height='16'%3E%3Ccircle cx='8' cy='8' r='3' fill='white' stroke='black'/%3E%3C/svg%3E\") 8 8, crosshair";
  const PIECE = 24;

  let room = $state<HTMLDivElement>();
  let field = $state<HTMLTextAreaElement>();
  let points: [number, number][] = [];
  let drawing = false;

  let size = $derived(remote.prefs.fit ? fitted(remote.frame, remote.room) : remote.frame);
  let pointer = $derived.by(() => {
    if (remote.pen) return "crosshair";
    if (!remote.controls) return "default";
    const shape = remote.cursor?.shape ?? "default";
    return shape === "none" ? DOT : shaped(shape);
  });

  $effect(() => {
    if (!room) return;
    const watch = new ResizeObserver(([entry]) => {
      remote.room = { width: entry.contentRect.width, height: entry.contentRect.height };
    });
    watch.observe(room);
    return () => watch.disconnect();
  });

  $effect(() => {
    if (!canvas) return;
    const target = canvas;
    const turn = (e: WheelEvent) => {
      if (!remote.controls) return;
      e.preventDefault();
      const { dx, dy } = scroll(e);
      remote.wheel(dx, dy);
    };
    target.addEventListener("wheel", turn, { passive: false });
    return () => target.removeEventListener("wheel", turn);
  });

  $effect(() => {
    if (remote.phase === "live") field?.focus({ preventScroll: true });
  });

  export function focus() {
    field?.focus({ preventScroll: true });
  }

  function at(e: MouseEvent) {
    return place(e, (canvas as HTMLCanvasElement).getBoundingClientRect());
  }

  function sketch(done: boolean) {
    if (!remote.pen || points.length === 0) return;
    remote.tell({ t: "draw", stroke: { color: remote.pen, width: 4, points } });
    points = done ? [] : [points[points.length - 1]];
  }

  function moved(e: PointerEvent) {
    const { x, y } = at(e);
    if (!remote.pen) {
      remote.move(x, y);
      return;
    }
    if (!drawing) return;
    points.push([x, y]);
    if (points.length >= PIECE) sketch(false);
  }

  function pressed(e: MouseEvent) {
    e.preventDefault();
    focus();
    const { x, y } = at(e);
    if (remote.pen) {
      drawing = e.button === 0;
      points = drawing ? [[x, y]] : [];
      return;
    }
    remote.button(x, y, e.button, true);
  }

  function released(e: MouseEvent) {
    e.preventDefault();
    if (remote.pen) {
      sketch(true);
      drawing = false;
      return;
    }
    const { x, y } = at(e);
    remote.button(x, y, e.button, false);
  }
</script>

<div class="room" class:real={!remote.prefs.fit} class:dim={remote.phase !== "live"} bind:this={room}>
  <div class="screen" style:width="{size.width}px" style:height="{size.height}px">
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <canvas
      bind:this={canvas}
      style:cursor={pointer}
      aria-label={$t("computers.session.screen_of", { name: remote.name })}
      onpointerdown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
      onpointermove={moved}
      onmousedown={pressed}
      onmouseup={released}
      onauxclick={(e) => e.preventDefault()}
      oncontextmenu={(e) => e.preventDefault()}
    ></canvas>
    {#if remote.theirs && remote.cursor}
      <svg
        class="their-pointer"
        viewBox="0 0 24 24"
        width="22"
        height="22"
        style:left="{remote.cursor.x * 100}%"
        style:top="{remote.cursor.y * 100}%"
        aria-hidden="true"
      >
        <path d="M4 3v15l4-3.6L10.6 20.5l3-1.3-2.6-5.9H17z" />
      </svg>
    {/if}
  </div>
  <textarea
    bind:this={field}
    class="keys"
    tabindex="-1"
    spellcheck="false"
    autocomplete="off"
    autocapitalize="off"
    aria-label={$t("computers.session.keys_of", { name: remote.name })}
    onkeydown={(e) => remote.keydown(e, e.currentTarget)}
    onkeyup={(e) => remote.keyup(e)}
    oninput={(e) => {
      if (!(e as unknown as InputEvent).isComposing) remote.write(e.currentTarget);
    }}
    oncompositionend={(e) => remote.write(e.currentTarget)}
  ></textarea>
</div>

<style>
  .room {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    background: #000;
    transition: opacity var(--duration-base, 200ms) ease;
  }

  .room.real {
    display: block;
    overflow: auto;
  }

  .room.dim {
    opacity: 0.35;
  }

  .screen {
    position: relative;
    flex: none;
    margin: auto;
  }

  canvas {
    display: block;
    width: 100%;
    height: 100%;
    touch-action: none;
    user-select: none;
    -webkit-user-select: none;
  }

  .their-pointer {
    position: absolute;
    margin: -3px 0 0 -4px;
    fill: white;
    stroke: black;
    stroke-width: 1.4;
    stroke-linejoin: round;
    pointer-events: none;
  }

  .keys {
    position: absolute;
    left: 50%;
    bottom: 0;
    width: 1px;
    height: 1px;
    padding: 0;
    border: none;
    outline: none;
    opacity: 0;
    resize: none;
    pointer-events: none;
  }

  @media (prefers-reduced-motion: reduce) {
    .room {
      transition: none;
    }
  }
</style>
