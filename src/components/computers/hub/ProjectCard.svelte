<script lang="ts">
  import { locale, t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import { say } from "$lib/computers/explain";
  import { folderName, type Hub } from "$lib/computers/hub.svelte";
  import { shownSize } from "$lib/computers/names";
  import type { Project } from "$lib/computers/types";
  import timeAgo from "$lib/time-ago";
  import Popup from "#components/tube/cards/Popup.svelte";
  import CIcon, { type CIconName } from "../CIcon.svelte";

  let {
    hub,
    project,
    onreview,
    onedit,
    onremove,
  }: {
    hub: Hub;
    project: Project;
    onreview: () => void;
    onedit: () => void;
    onremove: () => void;
  } = $props();

  let menu = $state(false);
  let more = $state<HTMLButtonElement>();
  let now = $derived(project.state);
  let busy = $derived(now.phase !== "idle");
  let closed = $derived(
    hub.closed[project.pin] || /^LINK_(NOT_ALLOWED|REFUSED)/.test(now.error ?? project.last?.error ?? ""),
  );
  let waiting = $derived(project.last?.waiting ?? null);
  let error = $derived(now.error ?? project.last?.error ?? null);
  let percent = $derived(now.bytes > 0 ? Math.min(100, Math.floor((now.bytesDone / now.bytes) * 100)) : 0);

  function pick(work: () => unknown) {
    menu = false;
    void work();
  }

  async function versions() {
    await hub.act(api.projectVersions(project.id).then(api.reveal));
  }
</script>

{#snippet item(icon: CIconName, label: string, work: () => unknown, danger = false)}
  <button class="menu-item" class:destructive={danger} role="menuitem" onclick={() => pick(work)}>
    <CIcon name={icon} />{label}
  </button>
{/snippet}

<li class="project">
  <div class="top">
    <h3 title={project.name}>{project.name}</h3>
    {#if project.live}<span class="tag tag-success">{$t("computers.projects.live")}</span>{/if}
    <button
      class="btn btn-ghost btn-sm btn-icon"
      bind:this={more}
      aria-haspopup="menu"
      aria-expanded={menu}
      aria-label={$t("computers.home.more", { name: project.name })}
      onclick={() => (menu = !menu)}><CIcon name="more" /></button
    >
  </div>

  <div class="ends">
    <span title={project.local}>
      <small>{$t("computers.home.this_one")}</small>{folderName(project.local)}
    </span>
    <span class="way" aria-label={$t(`computers.projects.${project.direction}`)}>
      <CIcon name={project.direction === "both" ? "both" : project.direction === "send" ? "right" : "left"} size={18} />
    </span>
    <span title={project.remote}>
      <small>{project.computer}{project.online ? "" : ` · ${$t("computers.home.offline")}`}</small>{folderName(project.remote)}
    </span>
  </div>

  <div class="now" role="status">
    {#if now.phase === "copying"}
      <progress max="100" value={percent} aria-label={project.name}></progress>
      <p>
        {$t("computers.projects.copying", { done: now.filesDone, all: now.files })} · {shownSize(now.bytesDone)} / {shownSize(now.bytes)}
      </p>
      {#if now.current}<p class="current"><bdi dir="ltr">{now.current}</bdi></p>{/if}
    {:else if busy}
      <p>
        <span class="spinner spinner-sm" aria-hidden="true"></span>{$t(now.phase === "history" ? "computers.projects.git_going" : "computers.projects.comparing")}
      </p>
    {:else if closed}
      <p class="wait"><CIcon name="lock" />{$t("computers.projects.closed", { name: project.computer })}</p>
    {:else if waiting}
      <p class="wait">
        <CIcon name="warning" />
        {$t(`computers.projects.wait_${waiting.for}`, { count: "count" in waiting ? waiting.count : 0, name: project.computer })}
      </p>
    {:else if error}
      <p class="wait bad"><CIcon name="warning" />{say(error)}</p>
    {:else if project.last?.atMs}
      <p>
        <CIcon name="check" />{$t("computers.projects.in_step")} · {timeAgo(project.last.atMs, $locale)}
        {#if project.git?.branch}· {project.git.branch}{/if}
      </p>
    {:else}
      <p>{$t("computers.projects.never")}</p>
    {/if}
    {#if !busy && now.failed.length > 0}
      <details>
        <summary>{$t("computers.projects.some_failed", { count: now.failed.length })}</summary>
        <ul>
          {#each now.failed.slice(0, 50) as [path, reason] (path)}<li><code><bdi dir="ltr">{path}</bdi></code> {say(reason)}</li>{/each}
        </ul>
      </details>
    {/if}
    {#if !busy && now.historyNote}<p class="current">{say(now.historyNote)}</p>{/if}
  </div>

  <div class="go">
    {#if busy}
      <button class="btn btn-secondary" onclick={() => void hub.act(api.stopProject(project.id))}>
        <CIcon name="stop" fill />{$t("computers.projects.stop")}
      </button>
    {:else if closed}
      <button class="btn btn-primary" onclick={() => void hub.connect({ kind: "known", value: project.pin })}>
        {$t("computers.projects.ask_access")}
      </button>
      <button class="btn btn-secondary" onclick={() => void hub.sync(project)}>{$t("computers.projects.again")}</button>
    {:else if waiting}
      <button class="btn btn-primary" onclick={onreview}>{$t("computers.projects.choose")}</button>
    {:else}
      <button class="btn btn-primary" onclick={() => void hub.sync(project)}>
        <CIcon name="refresh" />{$t("computers.projects.sync")}
      </button>
      <button class="btn btn-secondary" onclick={onreview}>{$t("computers.projects.see")}</button>
    {/if}
  </div>
</li>

{#if menu && more}
  <Popup anchor={more} class="popover" label={project.name} onclose={() => (menu = false)}>
    {@render item("folder", $t("computers.projects.open_here"), () => hub.act(api.reveal(project.local)))}
    {@render item("clock", $t("computers.projects.versions"), versions)}
    {@render item("sliders", $t("computers.projects.edit"), onedit)}
    <div class="menu-separator" role="separator"></div>
    {@render item("trash", $t("computers.projects.remove"), onremove, true)}
  </Popup>
{/if}

<style>
  .project {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-width: 0;
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
  }

  .top {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  h3 {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    font-size: var(--text-md);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ends {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    gap: var(--space-2);
  }

  .ends > span:not(.way) {
    display: flex;
    flex-direction: column;
    overflow: hidden;
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    background: var(--fill-1);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .way {
    color: var(--text-dim);
  }

  small {
    overflow: hidden;
    color: var(--text-dim);
    font-size: var(--text-xs);
    text-overflow: ellipsis;
  }

  .now {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-height: 20px;
    color: var(--text-muted);
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
  }

  .now p {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    text-wrap: pretty;
  }

  .now .current {
    display: block;
    overflow: hidden;
    color: var(--text-dim);
    font-size: var(--text-xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .wait {
    color: var(--warning);
  }

  .wait.bad {
    color: var(--danger);
  }

  progress {
    width: 100%;
    accent-color: var(--accent);
  }

  details ul {
    max-height: 160px;
    margin: var(--space-1) 0 0;
    padding: 0 0 0 var(--space-4);
    overflow-y: auto;
  }

  code {
    overflow-wrap: anywhere;
  }

  .go {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
</style>
