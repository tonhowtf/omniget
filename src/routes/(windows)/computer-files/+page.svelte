<script lang="ts">
  import { onMount } from "svelte";
  import { page } from "$app/state";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import { explain, learn } from "$lib/computers/explain";
  import { Folder } from "$lib/computers/folder.svelte";
  import { ALL, type Clash, type LinkEvent, type Transfer } from "$lib/computers/types";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import Moves from "#components/computers/files/Moves.svelte";
  import Pane from "#components/computers/files/Pane.svelte";
  import Toast from "#components/toast/Toast.svelte";

  const CLASHES: Clash[] = ["keepBoth", "replace", "skip"];
  const pin = page.url.searchParams.get("pin") ?? "";

  const here = new Folder(null);
  const there = new Folder(pin);
  let ready = $state(false);
  let name = $state("");
  let clash = $state<Clash>("keepBoth");
  let moves = $state.raw<Transfer[]>([]);
  let aim = $state("");

  onMount(() => {
    void begin();
    const stop = api.onLink(heard);
    let offDrop: (() => void) | undefined;
    let over = false;
    getCurrentWebview()
      .onDragDropEvent(({ payload }) => {
        if (payload.type === "drop" && payload.paths.length > 0 && there.path) void start(api.put(pin, payload.paths, there.path, clash));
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
    };
  });

  async function begin() {
    await learn();
    const [state, all] = await Promise.all([api.state().catch(() => null), api.transfers().catch(() => [])]);
    name = state?.computers.find((c) => c.pin === pin)?.name ?? "";
    moves = all.filter((m) => m.pin === pin);
    if (name) getCurrentWindow().setTitle(`${name} · ${$t("computers.files.title")}`).catch(() => {});
    ready = true;
  }

  function heard(event: LinkEvent) {
    if (event.event !== "transfer" || event.view.pin !== pin) return;
    const view = event.view;
    const before = moves.find((m) => m.id === view.id);
    moves = before ? moves.map((m) => (m.id === view.id ? view : m)) : [view, ...moves];
    if (view.phase !== "running" && before?.phase === "running") void (view.receiving ? here : there).refresh();
  }

  async function start(work: Promise<unknown>) {
    try {
      await work;
    } catch (e) {
      showToast("error", explain(e));
    }
  }

  const send = () => {
    if (there.path && here.picked.length > 0) void start(api.put(pin, here.picked, there.path, clash));
  };
  const bring = () => {
    if (here.path && there.picked.length > 0) void start(api.get(pin, there.picked, here.path, clash));
  };

  async function print(path: string) {
    showToast("info", $t("computers.files.printing"));
    await start(api.print(pin, path));
  }

  async function clear() {
    moves = (await api.transfers(true).catch(() => [])).filter((m) => m.pin === pin);
  }
</script>

<svelte:head><title>{$t("computers.files.title")}</title></svelte:head>

<main>
  {#if ready}
    <div class="panes">
      <Pane folder={here} title={$t("computers.home.this_one")} copy={send} copyLabel={$t("computers.files.send")} copyIcon="right" side="here" bind:aim />
      <div class="line" aria-hidden="true"></div>
      <Pane
        folder={there}
        title={name || $t("computers.files.other")}
        copy={bring}
        copyLabel={$t("computers.files.bring")}
        copyIcon="left"
        side="there"
        bind:aim
        onprint={(path) => void print(path)}
        onask={() => void start(api.open({ kind: "known", value: pin }, ALL))}
      />
    </div>
    <div class="options">
      <label>
        {$t("computers.files.clash")}
        <select class="select" bind:value={clash}>
          {#each CLASHES as value (value)}<option {value}>{$t(`computers.files.${value}`)}</option>{/each}
        </select>
      </label>
    </div>
    <Moves {moves} onclear={() => void clear()} />
  {/if}
</main>

<Toast />

<style>
  main {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
    background: var(--pane-bg);
    color: var(--text);
  }

  .panes {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .line {
    width: var(--hairline);
    background: var(--content-border);
  }

  .options {
    display: flex;
    justify-content: flex-end;
    padding: 0 var(--space-3) var(--space-2);
    color: var(--text-dim);
    font-size: var(--text-sm);
  }

  .options label {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
</style>
