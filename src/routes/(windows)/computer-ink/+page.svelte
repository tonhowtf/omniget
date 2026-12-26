<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import * as api from "$lib/computers/api";
  import type { Stroke } from "$lib/computers/types";

  let canvas = $state<HTMLCanvasElement>();
  let strokes: Stroke[] = [];

  function draw(stroke: Stroke) {
    const context = canvas?.getContext("2d");
    if (!canvas || !context || stroke.points.length === 0) return;
    const at = ([x, y]: [number, number]): [number, number] => [x * canvas!.width, y * canvas!.height];
    context.strokeStyle = stroke.color;
    context.lineWidth = stroke.width * devicePixelRatio;
    context.lineCap = "round";
    context.lineJoin = "round";
    context.beginPath();
    context.moveTo(...at(stroke.points[0]));
    for (const point of stroke.points) context.lineTo(...at(point));
    context.stroke();
  }

  function fit() {
    if (!canvas) return;
    canvas.width = Math.round(innerWidth * devicePixelRatio);
    canvas.height = Math.round(innerHeight * devicePixelRatio);
    strokes.forEach(draw);
  }

  onMount(() => {
    document.documentElement.style.background = "transparent";
    document.body.style.background = "transparent";
    let over = false;
    let stop: (() => void) | undefined;
    void listen<{ fresh: boolean; stroke: Stroke | null }>("link://ink", ({ payload }) => {
      if (payload.fresh) {
        strokes = [];
        fit();
      }
      if (payload.stroke) {
        strokes.push(payload.stroke);
        draw(payload.stroke);
      }
    }).then(async (off) => {
      if (over) return off();
      stop = off;
      strokes = (await api.drawing().catch(() => ({ strokes: [] }))).strokes;
      fit();
    });
    return () => {
      over = true;
      stop?.();
    };
  });
</script>

<svelte:window onresize={fit} />

<canvas bind:this={canvas} aria-hidden="true"></canvas>

<style>
  canvas {
    position: fixed;
    inset: 0;
    width: 100vw;
    height: 100vh;
    pointer-events: none;
  }
</style>
