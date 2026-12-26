<script lang="ts">
  import { onMount } from "svelte";
  import { locale, t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import { explain } from "$lib/computers/explain";
  import { slice, type Folder, type SortBy } from "$lib/computers/folder.svelte";
  import { shownSize } from "$lib/computers/names";
  import type { FileEntry } from "$lib/computers/types";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import timeAgo from "$lib/time-ago";
  import Popup from "#components/tube/cards/Popup.svelte";
  import Ask from "../Ask.svelte";
  import CIcon, { type CIconName } from "../CIcon.svelte";

  let {
    folder,
    title,
    copy,
    copyLabel,
    copyIcon,
    side,
    aim = $bindable(""),
    onprint,
    onask,
  }: {
    folder: Folder;
    title: string;
    copy: () => void;
    copyLabel: string;
    copyIcon: CIconName;
    side: string;
    aim?: string;
    onprint?: (path: string) => void;
    onask?: () => void;
  } = $props();

  const ROW = 30;
  const COLUMNS: SortBy[] = ["name", "size", "modifiedMs"];
  const PULL = 6;
  const id = $props.id();

  let box = $state<HTMLDivElement>();
  let top = $state(0);
  let height = $state(400);
  let at = $state(0);
  let menu = $state.raw<{ x: number; y: number } | null>(null);
  let naming = $state.raw<{ old: string | null } | null>(null);
  let name = $state("");
  let asksName = $state(false);
  let asksTrash = $state(false);
  let held = $state.raw<{ x: number; y: number } | null>(null);
  let rows = $derived(folder.shown);
  let seen = $derived(slice(rows.length, top, height, ROW));

  onMount(() => {
    void folder.start();
    const again = () => {
      if (folder.closed) void folder.start();
    };
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  });

  $effect(() => {
    if (!folder.path || !box) return;
    box.scrollTop = 0;
    at = 0;
  });

  function icon(entry: FileEntry): CIconName {
    return entry.dir ? "folder" : "file";
  }

  function go(entry: FileEntry) {
    if (entry.dir) void folder.open(folder.join(entry.name));
    else if (folder.pin === null) void api.reveal(folder.join(entry.name)).catch((e) => showToast("error", explain(e)));
    else copy();
  }

  function pick(e: MouseEvent, i: number) {
    at = i;
    folder.pick(rows[i].name, { add: e.metaKey || e.ctrlKey, range: e.shiftKey });
  }

  function context(e: MouseEvent, i: number) {
    e.preventDefault();
    at = i;
    if (!folder.chosen.has(rows[i].name)) folder.pick(rows[i].name);
    menu = { x: e.clientX, y: e.clientY };
  }

  function step(to: number, range: boolean) {
    if (rows.length === 0) return;
    at = Math.min(rows.length - 1, Math.max(0, to));
    folder.pick(rows[at].name, { range });
    if (!box) return;
    if (at * ROW < box.scrollTop) box.scrollTop = at * ROW;
    else if ((at + 1) * ROW > box.scrollTop + box.clientHeight) box.scrollTop = (at + 1) * ROW - box.clientHeight;
  }

  function key(e: KeyboardEvent) {
    const page = Math.max(1, Math.floor(height / ROW) - 1);
    const moves: Record<string, number> = {
      ArrowDown: at + 1,
      ArrowUp: at - 1,
      PageDown: at + page,
      PageUp: at - page,
      Home: 0,
      End: rows.length - 1,
    };
    if (e.key in moves) step(moves[e.key], e.shiftKey);
    else if (e.key === "Enter" && rows[at]) go(rows[at]);
    else if (e.key === "Backspace" && folder.parent) void folder.open(folder.parent);
    else if (e.key === "Delete" && folder.chosen.size > 0) asksTrash = true;
    else if (e.key === "F2" && folder.chosen.size === 1) rename();
    else if (e.key.toLowerCase() === "a" && (e.metaKey || e.ctrlKey)) folder.all();
    else if (e.key.length === 1 && !e.metaKey && !e.ctrlKey && !e.altKey) find(e.key);
    else return;
    e.preventDefault();
  }

  function find(letter: string) {
    const order = [...rows.keys()].map((i) => (at + 1 + i) % rows.length);
    const found = order.find((i) => rows[i].name.toLowerCase().startsWith(letter.toLowerCase()));
    if (found !== undefined) step(found, false);
  }

  function rename() {
    const [old] = folder.chosen;
    naming = { old };
    name = old;
    asksName = true;
  }

  function create() {
    naming = { old: null };
    name = "";
    asksName = true;
  }

  async function act(work: () => Promise<unknown>) {
    try {
      await work();
    } catch (e) {
      showToast("error", explain(e));
    }
    await folder.refresh();
  }

  function named() {
    const text = name.trim();
    const old = naming?.old ?? null;
    if (!text || text === old) return;
    void act(() =>
      old === null
        ? api.manage(folder.pin, { ask: "makeDir", path: folder.join(text) })
        : api.manage(folder.pin, { ask: "rename", path: folder.join(old), to: text }),
    );
  }

  function press(e: PointerEvent, i: number) {
    if (e.button !== 0 || e.pointerType === "touch") return;
    const from = { x: e.clientX, y: e.clientY };
    const move = (now: PointerEvent) => {
      if (!held && Math.hypot(now.clientX - from.x, now.clientY - from.y) < PULL) return;
      if (!held && !folder.chosen.has(rows[i]?.name)) folder.pick(rows[i].name);
      held = { x: now.clientX, y: now.clientY };
      aim = document.elementFromPoint(now.clientX, now.clientY)?.closest<HTMLElement>("[data-side]")?.dataset.side ?? "";
    };
    const stop = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", stop);
      held = null;
      aim = "";
    };
    const up = () => {
      const dropped = held !== null && aim !== "" && aim !== side;
      stop();
      if (dropped) copy();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", stop);
  }

  function run(work: () => unknown) {
    menu = null;
    void work();
  }
</script>

{#snippet item(icon: CIconName, label: string, work: () => unknown, danger = false)}
  <button class="menu-item" class:destructive={danger} role="menuitem" onclick={() => run(work)}><CIcon name={icon} />{label}</button>
{/snippet}

<section class="pane" data-side={side} aria-label={title} aria-busy={folder.busy}>
  <header>
    <h2>{title}</h2>
    {#if folder.busy}<span class="spinner spinner-sm" aria-hidden="true"></span>{/if}
    <select
      class="select"
      aria-label={$t("computers.files.places")}
      value={folder.places.find((p) => p.path === folder.path)?.path ?? ""}
      onchange={(e) => e.currentTarget.value && void folder.open(e.currentTarget.value)}
    >
      <option value="" disabled>{$t("computers.files.places")}</option>
      {#each folder.places as place (place.path)}
        <option value={place.path}>{place.id === "drive" ? place.path : $t(`computers.files.${place.id}`)}</option>
      {/each}
    </select>
  </header>

  {#if folder.closed}
    <div class="empty-state">
      <CIcon name="lock" size={28} />
      <p class="empty-state-hint">{$t("computers.projects.closed", { name: title })}</p>
      <div class="btn-row">
        <button class="btn btn-primary" onclick={() => onask?.()}>{$t("computers.projects.ask_access")}</button>
        <button class="btn btn-secondary" onclick={() => void folder.start()}>{$t("computers.projects.again")}</button>
      </div>
    </div>
  {:else}
    <div class="tools">
      <button
        class="btn btn-ghost btn-sm btn-icon"
        aria-label={$t("computers.files.up")}
        disabled={!folder.parent}
        onclick={() => folder.parent && void folder.open(folder.parent)}><CIcon name="up" /></button
      >
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void folder.open(new FormData(e.currentTarget).get("path") as string);
        }}
      >
        <input class="input" name="path" type="text" dir="ltr" spellcheck="false" autocomplete="off" aria-label={$t("computers.files.path")} value={folder.path} />
      </form>
      <button class="btn btn-ghost btn-sm btn-icon" aria-label={$t("computers.files.refresh")} onclick={() => void folder.refresh()}>
        <CIcon name="refresh" />
      </button>
      <button class="btn btn-ghost btn-sm btn-icon" aria-label={$t("computers.files.new_folder")} onclick={create}><CIcon name="plus" /></button>
      <button
        class="btn btn-ghost btn-sm btn-icon"
        aria-pressed={folder.hidden}
        aria-label={$t("computers.files.show_hidden")}
        onclick={() => (folder.hidden = !folder.hidden)}><CIcon name={folder.hidden ? "eye" : "hidden"} /></button
      >
    </div>
    {#if folder.why}<p class="field-error" role="alert">{folder.why}</p>{/if}
    <div class="columns">
      {#each COLUMNS as column (column)}
        <button
          class={column}
          aria-pressed={folder.sort.by === column}
          onclick={() => folder.by(column)}
          >{$t(`computers.files.by_${column}`)}{#if folder.sort.by === column}<span class="turn" class:down={folder.sort.down}><CIcon name="up" size={11} /></span>{/if}</button
        >
      {/each}
    </div>
    <div
      class="rows"
      class:over={aim === side && !held}
      role="listbox"
      aria-multiselectable="true"
      aria-label={folder.path}
      aria-activedescendant={rows[at] ? `${id}-${at}` : undefined}
      tabindex="0"
      bind:this={box}
      bind:clientHeight={height}
      onscroll={() => (top = box?.scrollTop ?? 0)}
      onkeydown={key}
    >
      <div class="all" style:height="{rows.length * ROW}px">
        {#each rows.slice(seen.from, seen.to) as entry, n (entry.name)}
          {@const i = seen.from + n}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div
            id="{id}-{i}"
            class="row"
            class:chosen={folder.chosen.has(entry.name)}
            class:here={i === at}
            class:dim={entry.hidden}
            role="option"
            tabindex="-1"
            aria-selected={folder.chosen.has(entry.name)}
            aria-setsize={rows.length}
            aria-posinset={i + 1}
            style:top="{i * ROW}px"
            onclick={(e) => pick(e, i)}
            ondblclick={() => go(entry)}
            oncontextmenu={(e) => context(e, i)}
            onpointerdown={(e) => press(e, i)}
          >
            <span class="name"><CIcon name={icon(entry)} /><span title={entry.name}>{entry.name}</span></span>
            <span class="size">{entry.dir ? "" : shownSize(entry.size)}</span>
            <span class="modifiedMs">{entry.modifiedMs ? timeAgo(entry.modifiedMs, $locale) : ""}</span>
          </div>
        {/each}
      </div>
      {#if rows.length === 0 && !folder.busy && !folder.why}<p class="none">{$t("computers.files.empty")}</p>{/if}
    </div>
    <footer>
      <span>
        {folder.chosen.size > 0
          ? $t("computers.files.selected", { count: folder.chosen.size })
          : $t(folder.truncated ? "computers.files.first" : "computers.files.items", { count: rows.length })}
      </span>
      <button class="btn btn-primary btn-sm" disabled={folder.chosen.size === 0} onclick={copy}><CIcon name={copyIcon} />{copyLabel}</button>
    </footer>
  {/if}
</section>

{#if held}
  <div class="held" style:left="{held.x + 12}px" style:top="{held.y + 12}px" aria-hidden="true">
    <CIcon name="file" />{$t("computers.files.selected", { count: folder.chosen.size })}
  </div>
{/if}

{#if menu}
  <Popup point={menu} class="popover" label={title} onclose={() => (menu = null)}>
    {@render item(copyIcon, copyLabel, copy)}
    {#if onprint && folder.chosen.size === 1 && rows[at] && !rows[at].dir}
      {@render item("print", $t("computers.files.print"), () => onprint(folder.join(rows[at].name)))}
    {/if}
    {#if folder.pin === null && folder.chosen.size === 1}
      {@render item("folder", $t("computers.show_in_folder"), () => act(() => api.reveal(folder.picked[0])))}
    {/if}
    <div class="menu-separator" role="separator"></div>
    {#if folder.chosen.size === 1}{@render item("pen", $t("computers.home.rename"), rename)}{/if}
    {@render item("trash", $t("computers.files.trash"), () => (asksTrash = true), true)}
  </Popup>
{/if}

<Ask
  bind:isOpen={asksName}
  title={naming?.old ? $t("computers.home.rename") : $t("computers.files.new_folder")}
  yes={naming?.old ? $t("computers.save") : $t("computers.files.create")}
  onyes={named}
>
  <input class="input" type="text" maxlength="200" spellcheck="false" aria-label={$t("computers.files.by_name")} bind:value={name} />
</Ask>
<Ask
  bind:isOpen={asksTrash}
  title={$t("computers.files.ask_trash", { count: folder.chosen.size })}
  body={$t("computers.files.trash_hint", { name: title })}
  yes={$t("computers.files.trash")}
  danger
  onyes={() => void act(() => api.manage(folder.pin, { ask: "trash", paths: folder.picked }))}
/>

<style>
  .pane {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
    padding: var(--space-3);
  }

  header,
  .tools,
  footer {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  h2 {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    font-size: var(--text-md);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  header .select {
    max-width: 150px;
  }

  form {
    flex: 1;
    min-width: 0;
  }

  .input {
    width: 100%;
  }

  .columns,
  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 82px 96px;
    align-items: center;
    gap: var(--space-2);
    padding: 0 var(--space-2);
  }

  .columns button {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 2px 0;
    border: 0;
    background: transparent;
    color: var(--text-dim);
    font-size: var(--text-xs);
    cursor: pointer;
  }

  .columns .size,
  .columns .modifiedMs {
    justify-content: flex-end;
  }

  .turn {
    display: inline-flex;
  }

  .turn.down {
    transform: rotate(180deg);
  }

  .rows {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    border-radius: var(--radius-md);
    background: var(--surface);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
  }

  .rows:focus-visible {
    outline: var(--focus-ring);
    outline-offset: -2px;
  }

  .rows.over {
    box-shadow: inset 0 0 0 2px var(--accent);
  }

  .all {
    position: relative;
  }

  .row {
    position: absolute;
    inset-inline: 0;
    height: 30px;
    font-size: var(--text-sm);
    cursor: default;
  }

  .row.chosen {
    background: var(--accent-soft);
  }

  .rows:focus .row.here {
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 60%, transparent);
  }

  .dim {
    opacity: 0.6;
  }

  .name {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  .name span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row .size,
  .row .modifiedMs {
    overflow: hidden;
    color: var(--text-dim);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
    text-align: end;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  footer span {
    flex: 1;
    color: var(--text-dim);
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
  }

  .held {
    position: fixed;
    z-index: 10;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 5px 10px;
    border-radius: var(--radius-md);
    background: var(--popup-bg);
    box-shadow: var(--elev-2);
    font-size: var(--text-sm);
    pointer-events: none;
  }

  .none {
    margin: 0;
    padding: var(--space-6);
    color: var(--text-dim);
    font-size: var(--text-sm);
    text-align: center;
  }

  .field-error {
    margin: 0;
  }

  @media (max-width: 860px) {
    .columns,
    .row {
      grid-template-columns: minmax(0, 1fr) 74px;
    }

    .modifiedMs {
      display: none !important;
    }
  }
</style>
