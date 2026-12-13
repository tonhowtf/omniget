<script lang="ts">
  import Confetti from "#components/celebrate/Confetti.svelte";
  import LoopMascot from "#components/mascot/LoopMascot.svelte";
  import type { HomeArt } from "$lib/home/omnibox-controller";

  let {
    art,
    size = 120,
    celebrate = false,
    interactive = false,
    label = "",
    onclick,
  }: {
    art: HomeArt;
    size?: number;
    celebrate?: boolean;
    interactive?: boolean;
    label?: string;
    onclick?: () => void;
  } = $props();
</script>

<div class="home-hero" style:--hero-size="{size}px">
  <LoopMascot
    variant={art}
    {size}
    {celebrate}
    {interactive}
    alt={label}
    {onclick}
  />
  <Confetti active={celebrate} />
</div>

<style>
  .home-hero {
    position: relative;
    display: grid;
    place-items: center;
    width: var(--hero-size);
    height: var(--hero-size);
    transition: width var(--duration-base, 200ms) var(--ease-out), height var(--duration-base, 200ms) var(--ease-out);
  }

  @media (prefers-reduced-motion: reduce) {
    .home-hero {
      transition: none;
    }
  }
</style>
