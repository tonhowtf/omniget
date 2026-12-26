<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import { explain, learn } from "$lib/computers/explain";
  import { ALL, type AskRequest, type Guests, type Hosted, type Permissions } from "$lib/computers/types";
  import { formatDuration } from "$lib/download-format";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import Allowed from "#components/computers/Allowed.svelte";
  import CIcon from "#components/computers/CIcon.svelte";
  import Talk from "#components/computers/session/Talk.svelte";
  import Toast from "#components/toast/Toast.svelte";

  const GOODBYE = 4000;
  const LOOK_FIRST = 1000;
  const NOTHING: Guests = { asking: [], offers: [], hosting: [], talk: {}, deeds: [], halted: false };

  let guests = $state.raw<Guests>(NOTHING);
  let loaded = $state(false);
  let hosted = $state(false);
  let soon = $state(false);
  let chosen = $state<Record<string, Permissions>>({});
  let always = $state<Record<string, boolean>>({});
  let panel = $state<Record<string, "allowed" | "chat" | "deeds" | null>>({});
  let now = $state(Date.now());
  let page = $state<HTMLElement>();
  let seen = $state("");
  let asked = 0;

  let cards = $derived([...guests.asking.map((a) => a.id), ...guests.offers.map((o) => o.pin)].join(" "));
  let ready = $derived(seen === cards);
  let quiet = $derived(
    loaded && guests.asking.length === 0 && guests.offers.length === 0 && guests.hosting.length === 0,
  );

  async function refresh() {
    const turn = ++asked;
    try {
      const next = await api.guests(page?.offsetHeight ?? 0);
      if (turn !== asked) return;
      guests = next;
      loaded = true;
      hosted ||= next.hosting.length > 0;
    } catch (e) {
      showToast("error", explain(e));
    }
  }

  onMount(() => {
    void learn().then(refresh);
    const stop = api.onLink((event) => {
      if (event.event === "chat") panel[event.session] = "chat";
      if (["asking", "askClosed", "offered", "hosting", "chat", "activity"].includes(event.event)) void refresh();
    });
    const tick = setInterval(() => (now = Date.now()), 1000);
    return () => {
      stop();
      clearInterval(tick);
    };
  });

  $effect(() => {
    if (!page) return;
    const watch = new ResizeObserver(() => void refresh());
    watch.observe(page);
    return () => watch.disconnect();
  });

  $effect(() => {
    const shown = cards;
    const timer = setTimeout(() => (seen = shown), LOOK_FIRST);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    if (!quiet) return;
    const timer = setTimeout(() => void getCurrentWindow().close(), hosted || soon ? GOODBYE : 0);
    return () => clearTimeout(timer);
  });

  async function act(work: Promise<unknown>) {
    try {
      await work;
      await refresh();
    } catch (e) {
      showToast("error", explain(e));
    }
  }

  const wanted = (request: AskRequest) => chosen[request.id] ?? request.want;

  function allow(request: AskRequest) {
    soon = true;
    void act(
      api.answer(request.id, { allow: true, always: always[request.id] ?? false, permissions: wanted(request) }),
    );
  }

  function open(session: Hosted, name: "allowed" | "chat" | "deeds") {
    panel[session.id] = panel[session.id] === name ? null : name;
  }

  function show(offer: { pin: string }) {
    void act(api.open({ kind: "offer", value: offer.pin }, ALL));
  }
</script>

<main bind:this={page}>
  {#each guests.asking as request (request.id)}
    <section class="card" aria-labelledby="ask-{request.id}">
      <h1 id="ask-{request.id}">
        {$t(request.want.input ? "computers.guests.wants_control" : "computers.guests.wants_view", { name: request.name })}
      </h1>
      {#if !request.known}<p class="hint">{$t("computers.guests.first_time")}</p>{/if}
      <p class="number" aria-label={request.number.split("").join(" ")}>
        <span>{request.number.slice(0, 3)}</span><span>{request.number.slice(3)}</span>
      </p>
      <p class="hint">{$t("computers.guests.check_number")}</p>
      <Allowed value={wanted(request)} onchange={(value) => (chosen[request.id] = value)} />
      <label class="always">
        <input
          type="checkbox"
          class="checkbox"
          checked={always[request.id] ?? false}
          onchange={(e) => (always[request.id] = e.currentTarget.checked)}
        />
        <span>{$t("computers.guests.always", { name: request.name })}</span>
      </label>
      <div class="buttons">
        <button class="btn btn-secondary" onclick={() => void act(api.answer(request.id, { allow: false }))}>
          {$t("computers.refuse")}
        </button>
        <button class="btn btn-primary" disabled={!ready} onclick={() => allow(request)}>{$t("computers.allow")}</button>
      </div>
      <button class="btn btn-ghost btn-sm" onclick={() => void act(api.answer(request.id, { allow: false, block: true }))}>
        {$t("computers.guests.block")}
      </button>
      <p class="from">{request.address}</p>
    </section>
  {/each}

  {#each guests.offers as offer (offer.pin)}
    <section class="card" aria-labelledby="offer-{offer.pin}">
      <h1 id="offer-{offer.pin}">{$t("computers.guests.offers", { name: offer.name })}</h1>
      <div class="buttons">
        <button class="btn btn-secondary" onclick={() => void act(api.answer(offer.pin, { allow: false }))}>
          {$t("computers.guests.not_now")}
        </button>
        <button class="btn btn-primary" disabled={!ready} onclick={() => show(offer)}>{$t("computers.guests.see")}</button>
      </div>
    </section>
  {/each}

  {#each guests.hosting as session (session.id)}
    {@const deeds = guests.deeds.filter((d) => d.pin === session.pin && d.atMs >= session.startedMs)}
    <section class="card" aria-labelledby="host-{session.id}">
      <header>
        <span class="live" aria-hidden="true"></span>
        <div>
          <h1 id="host-{session.id}">
            {$t(session.grant.input ? "computers.guests.controls" : "computers.guests.sees", { name: session.name })}
          </h1>
          <p class="hint">{formatDuration(Math.max(0, now - session.startedMs) / 1000)}</p>
        </div>
      </header>
      <button class="btn btn-destructive btn-block" onclick={() => void act(api.kick(session.id))}>
        {$t("computers.session.disconnect")}
      </button>
      <div class="segmented segmented-fill" role="group" aria-label={session.name}>
        {#each ["chat", "allowed", "deeds"] as const as name (name)}
          <button
            class="segmented-btn"
            class:active={panel[session.id] === name}
            aria-expanded={panel[session.id] === name}
            onclick={() => open(session, name)}>{$t(`computers.guests.${name}`)}</button
          >
        {/each}
      </div>
      {#if panel[session.id] === "chat"}
        <div class="chat">
          <Talk
            lines={guests.talk[session.id] ?? []}
            empty={$t("computers.session.chat_empty", { name: session.name })}
            say={(text) => void act(api.say(session.id, text))}
          />
        </div>
      {:else if panel[session.id] === "allowed"}
        <Allowed value={session.grant} open onchange={(value) => void act(api.regrant(session.id, value))} />
      {:else if panel[session.id] === "deeds"}
        {#if deeds.length === 0}
          <p class="hint">{$t("computers.guests.no_deeds")}</p>
        {:else}
          <ol class="deeds">
            {#each deeds.toReversed() as deed, i (i)}
              <li><strong>{$t(`computers.area.${deed.area}`)}</strong><span><bdi dir="ltr">{deed.detail}</bdi></span></li>
            {/each}
          </ol>
        {/if}
      {/if}
    </section>
  {/each}

  {#if quiet && hosted}
    <section class="card over">
      <CIcon name="check" size={24} />
      <h1>{$t("computers.guests.over")}</h1>
      <p class="hint">{$t("computers.guests.over_hint")}</p>
    </section>
  {:else if loaded && !quiet}
    <button class="btn btn-ghost btn-sm" onclick={() => void act(api.halt(true))}>
      <CIcon name="shield" />{$t("computers.guests.pause")}
    </button>
  {/if}
</main>

<Toast />

<style>
  :global(html),
  :global(body) {
    background: var(--pane-bg);
  }

  main {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-3);
    color: var(--text);
  }

  .card {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
  }

  .over {
    align-items: center;
    text-align: center;
  }

  header {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
  }

  h1 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
    line-height: var(--leading-md);
    text-wrap: balance;
    overflow-wrap: anywhere;
  }

  .number {
    display: flex;
    justify-content: center;
    gap: 0.35em;
    margin: 0;
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background: var(--fill-1);
    font-size: 38px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.06em;
    line-height: 1.1;
    direction: ltr;
  }

  .hint {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
    text-wrap: pretty;
  }

  .from {
    margin: 0;
    color: var(--text-dim);
    font-size: var(--text-xs);
    text-align: center;
    direction: ltr;
  }

  .always {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
    font-size: var(--text-sm);
    line-height: var(--leading-base);
  }

  .always span {
    overflow-wrap: anywhere;
  }

  .buttons {
    display: flex;
    gap: var(--space-2);
  }

  .buttons .btn {
    flex: 1;
  }

  .live {
    width: 10px;
    height: 10px;
    margin-top: 5px;
    flex: none;
    border-radius: 50%;
    background: var(--danger);
  }

  .chat {
    display: flex;
    height: 240px;
  }

  .deeds {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    max-height: 240px;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
    font-size: var(--text-sm);
  }

  .deeds li {
    display: flex;
    flex-direction: column;
  }

  .deeds span {
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    overflow-wrap: anywhere;
  }
</style>
