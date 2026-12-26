<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { t } from "$lib/i18n";
  import { onLink } from "$lib/computers/api";
  import { HelperTalk } from "$lib/computers/helper.svelte";
  import { shownSize } from "$lib/computers/names";
  import { Remote } from "$lib/computers/session.svelte";
  import type { PowerAction } from "$lib/computers/types";
  import Ask from "#components/computers/Ask.svelte";
  import CIcon from "#components/computers/CIcon.svelte";
  import About from "#components/computers/session/About.svelte";
  import Assistant from "#components/computers/session/Assistant.svelte";
  import Bar from "#components/computers/session/Bar.svelte";
  import Door from "#components/computers/session/Door.svelte";
  import Ports from "#components/computers/session/Ports.svelte";
  import Stage from "#components/computers/session/Stage.svelte";
  import Talk from "#components/computers/session/Talk.svelte";
  import Toast from "#components/toast/Toast.svelte";

  const SHOWN_FIRST = 3000;

  const remote = new Remote();
  let canvas = $state<HTMLCanvasElement>();
  let stage = $state<ReturnType<typeof Stage>>();
  let full = $state(false);
  let near = $state(false);
  let busy = $state(false);
  let ports = $state(false);
  let about = $state(false);
  let power = $state<PowerAction | null>(null);
  let asks = $state(false);
  let dropping = $state(false);
  let talk = $state.raw<HelperTalk | null>(null);

  let live = $derived(remote.phase === "live");
  let showsBar = $derived(!full || near || busy || remote.pen !== null || !live);
  let percent = $derived(
    remote.moving && remote.moving.bytes > 0 ? Math.floor((remote.moving.bytesDone / remote.moving.bytes) * 100) : 0,
  );

  onMount(() => {
    if (canvas) void remote.start(canvas);
    const here = getCurrentWindow().label;
    const stop = onLink((event) => {
      if (event.event !== "again") remote.happened(event);
      else if (event.window === here) void remote.again();
    });
    const seen = () => remote.look();
    const focused = () => {
      void remote.focus(true);
      if (document.activeElement === document.body) stage?.focus();
    };
    const blurred = () => void remote.focus(false);
    document.addEventListener("visibilitychange", seen);
    window.addEventListener("focus", focused);
    window.addEventListener("blur", blurred);
    let offDrop: (() => void) | undefined;
    let over = false;
    getCurrentWebview()
      .onDragDropEvent(({ payload }) => {
        dropping = (payload.type === "enter" || payload.type === "over") && live && remote.grant.files;
        if (payload.type === "drop" && live && remote.grant.files) void remote.drop(payload.paths);
      })
      .then((off) => {
        if (over) off();
        else offDrop = off;
      })
      .catch(() => {});
    return () => {
      over = true;
      stop();
      offDrop?.();
      document.removeEventListener("visibilitychange", seen);
      window.removeEventListener("focus", focused);
      window.removeEventListener("blur", blurred);
      remote.close();
    };
  });

  $effect(() => {
    const session = remote.session;
    if (session && talk?.pin !== session.pin) talk = new HelperTalk(session.pin, session.name);
  });

  $effect(() => {
    if (remote.name) getCurrentWindow().setTitle(remote.name).catch(() => {});
  });

  $effect(() => {
    if (!full) return;
    near = true;
    const timer = setTimeout(() => (near = false), SHOWN_FIRST);
    return () => clearTimeout(timer);
  });

  async function toggleFull() {
    const window = getCurrentWindow();
    try {
      await window.setFullscreen(!full);
      full = await window.isFullscreen();
    } catch {
      full = false;
    }
    stage?.focus();
  }

  async function resized() {
    full = await getCurrentWindow()
      .isFullscreen()
      .catch(() => false);
  }

  function hover(e: PointerEvent) {
    if (full) near = e.clientY < 4 || (near && e.clientY < 70);
  }

  function openAbout() {
    remote.tell({ t: "about" });
    about = true;
  }

  function askPower(action: PowerAction) {
    power = action;
    asks = true;
  }
</script>

<svelte:window onresize={() => void resized()} onpointermove={hover} />

<main class="window">
  {#if showsBar}
    <Bar
      {remote}
      {full}
      bind:busy
      onfull={() => void toggleFull()}
      onports={() => (ports = true)}
      onabout={openAbout}
      onpower={askPower}
    />
  {/if}
  <div class="body">
    <div class="stage">
      <Stage {remote} bind:canvas bind:this={stage} />
      {#if !live}<Door {remote} />{/if}
      {#if remote.missing}
        <p class="note" role="status"><CIcon name="warning" />{$t(`computers.session.${remote.missing}`)}</p>
      {:else if remote.alone}
        <p class="note" role="status"><CIcon name="info" />{$t("computers.session.alone", { name: remote.name })}</p>
      {/if}
      {#if live && remote.copied}
        <div class="chip" role="status">
          <CIcon name="clip" />
          <span>
            {remote.copied.names.length === 1
              ? remote.copied.names[0]
              : $t("computers.session.copied_there", { count: remote.copied.names.length })}
            <small>{shownSize(remote.copied.bytes)}</small>
          </span>
          <button class="btn btn-primary btn-sm" onclick={() => void remote.bring()}>{$t("computers.session.bring_here")}</button>
          <button class="btn btn-ghost btn-sm btn-icon" aria-label={$t("computers.close")} onclick={() => (remote.copied = null)}>
            <CIcon name="close" />
          </button>
        </div>
      {:else if live && remote.moving}
        <div class="chip" role="status">
          <CIcon name={remote.moving.receiving ? "download" : "upload"} />
          <span>{remote.moving.title}</span>
          <progress max="100" value={percent}></progress>
          <small>{percent}%</small>
        </div>
      {/if}
      {#if dropping}
        <div class="drop"><CIcon name="upload" size={28} />{$t("computers.session.drop", { name: remote.name })}</div>
      {/if}
    </div>
    {#if live && remote.panel}
      <aside class="side" aria-label={remote.panel === "ai" ? $t("computers.ai.title") : $t("computers.session.chat")}>
        <header>
          <h2>{remote.panel === "ai" ? $t("computers.ai.title") : $t("computers.session.chat")}</h2>
          <button class="btn btn-ghost btn-sm btn-icon" aria-label={$t("computers.close")} onclick={() => remote.open(null)}>
            <CIcon name="close" />
          </button>
        </header>
        {#if remote.panel === "chat"}
          <Talk
            lines={remote.lines}
            empty={$t("computers.session.chat_empty", { name: remote.name })}
            say={(text) => remote.chat(text)}
            autofocus
          />
        {:else if talk}
          <Assistant {talk} commands={remote.grant.commands} />
        {/if}
      </aside>
    {/if}
  </div>
</main>

{#if remote.session}
  <Ports pin={remote.session.pin} name={remote.name} bind:isOpen={ports} />
  <About {remote} bind:isOpen={about} />
{/if}

{#if power}
  <Ask
    bind:isOpen={asks}
    title={$t(`computers.power.ask_${power}`, { name: remote.name })}
    body={$t(`computers.power.body_${power}`)}
    yes={$t(`computers.power.${power}`)}
    danger={power !== "sleep"}
    onyes={() => {
      if (power) remote.power(power);
    }}
  />
{/if}

<Toast />

<style>
  .window {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
    background: var(--pane-bg);
    color: var(--text);
  }

  .body {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .stage {
    position: relative;
    flex: 1;
    min-width: 0;
    background: #000;
  }

  .side {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    width: min(340px, 45vw);
    padding: var(--space-3);
    border-inline-start: var(--hairline) solid var(--content-border);
    background: var(--pane-bg);
  }

  .side header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .side h2 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
  }

  .note,
  .chip {
    position: absolute;
    inset-inline: 0;
    bottom: var(--space-4);
    width: fit-content;
    max-width: calc(100% - 32px);
    margin: 0 auto;
    border-radius: var(--radius-lg);
    box-shadow: var(--elev-3);
  }

  .note {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    top: var(--space-4);
    bottom: auto;
    padding: var(--space-2) var(--space-4) var(--space-2) var(--space-3);
    background: var(--popup-bg);
    color: var(--text);
    font-size: var(--text-sm);
    line-height: var(--leading-sm);
    text-wrap: balance;
  }

  .note > :global(svg) {
    flex: none;
    color: var(--warning);
  }

  .chip {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-2) var(--space-2) var(--space-3);
    background: var(--popup-bg);
    font-size: var(--text-sm);
  }

  .chip span {
    overflow: hidden;
    max-width: 320px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  small {
    color: var(--text-dim);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }

  progress {
    width: 120px;
    accent-color: var(--accent);
  }

  .drop {
    position: absolute;
    inset: var(--space-4);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    border: 2px dashed var(--accent);
    border-radius: var(--radius-xl);
    background: color-mix(in srgb, var(--popup-bg) 82%, transparent);
    font-size: var(--text-lg);
    font-weight: 600;
    pointer-events: none;
  }
</style>
