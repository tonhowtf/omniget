<script lang="ts">
  import { untrack } from "svelte";
  import { open as choose } from "@tauri-apps/plugin-dialog";
  import { t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import { explain } from "$lib/computers/explain";
  import { folderName, suggestedFolder, type Hub } from "$lib/computers/hub.svelte";
  import type { Computer, Direction, Project, ProjectDraft } from "$lib/computers/types";
  import Sheet from "../Sheet.svelte";
  import Picker from "./Picker.svelte";

  let {
    hub,
    project,
    computers,
    isOpen = $bindable(false),
    onsaved,
  }: {
    hub: Hub;
    project: Project | null;
    computers: Computer[];
    isOpen?: boolean;
    onsaved: (project: Project) => void;
  } = $props();

  const WAYS: Direction[] = ["both", "send", "receive"];
  const BLANK: ProjectDraft = {
    id: "",
    name: "",
    local: "",
    pin: "",
    remote: "",
    direction: "both",
    live: false,
    env: false,
    gitignored: false,
    extra: [],
  };

  let draft = $state<ProjectDraft>({ ...BLANK });
  let extra = $state("");
  let typed = $state(false);
  let browsing = $state(false);
  let saving = $state(false);
  let error = $state("");
  let other = $derived(computers.find((c) => c.pin === draft.pin)?.name ?? "");

  $effect(() => {
    if (isOpen) untrack(reset);
  });

  function reset() {
    const { id, name, local, pin, remote, direction, live, env, gitignored, extra: skipped } = project ?? {
      ...BLANK,
      pin: (computers.find((c) => c.online) ?? computers[0])?.pin ?? "",
    };
    draft = { id, name, local, pin, remote, direction, live, env, gitignored, extra: skipped };
    extra = skipped.join("\n");
    typed = remote !== "";
    browsing = false;
    error = "";
  }

  async function chooseLocal() {
    const path = await choose({ directory: true, multiple: false, defaultPath: draft.local || undefined }).catch(() => null);
    if (typeof path !== "string") return;
    draft.local = path;
    if (!draft.name || !project) draft.name = folderName(path);
    if (!typed) draft.remote = suggestedFolder(folderName(path));
  }

  async function save() {
    saving = true;
    error = "";
    try {
      const lines = extra.split("\n").map((l) => l.trim()).filter(Boolean);
      const saved = await api.saveProject({ ...$state.snapshot(draft), extra: lines });
      isOpen = false;
      await hub.list().catch(() => {});
      onsaved(saved);
    } catch (e) {
      error = explain(e);
    } finally {
      saving = false;
    }
  }
</script>

<Sheet bind:isOpen title={project ? $t("computers.projects.edit") : $t("computers.projects.new")} onsubmit={() => void save()}>
  <div class="field">
    <span class="field-label" id="project-local">{$t("computers.projects.folder_here")}</span>
    <div class="line">
      <span class="path" class:none={!draft.local} title={draft.local}>{#if draft.local}<bdi dir="ltr">{draft.local}</bdi>{:else}{$t("computers.projects.no_folder")}{/if}</span>
      <button type="button" class="btn btn-secondary" aria-describedby="project-local" onclick={() => void chooseLocal()}>
        {$t("computers.projects.choose_folder")}
      </button>
    </div>
  </div>

  <label class="field">
    <span class="field-label">{$t("computers.projects.with")}</span>
    <select class="select" bind:value={draft.pin}>
      {#each computers as computer (computer.pin)}<option value={computer.pin}>{computer.name}</option>{/each}
    </select>
  </label>

  <div class="field">
    <label class="field-label" for="project-remote">{$t("computers.projects.folder_there", { name: other })}</label>
    <div class="line">
      <input
        id="project-remote"
        class="input"
        type="text"
        dir="ltr"
        spellcheck="false"
        placeholder="~/Projects"
        bind:value={draft.remote}
        oninput={() => (typed = true)}
      />
      <button type="button" class="btn btn-secondary" aria-expanded={browsing} disabled={!draft.pin} onclick={() => (browsing = !browsing)}>
        {$t("computers.projects.browse")}
      </button>
    </div>
    <span class="field-hint">{$t("computers.projects.folder_hint")}</span>
    {#if browsing}
      {#key draft.pin}
        <Picker
          pin={draft.pin}
          name={other}
          onask={() => void hub.connect({ kind: "known", value: draft.pin })}
          onpick={(path) => {
            draft.remote = path;
            typed = true;
            browsing = false;
          }}
        />
      {/key}
    {/if}
  </div>

  <div class="segmented segmented-fill" role="radiogroup" aria-label={$t("computers.projects.way")}>
    {#each WAYS as way (way)}
      <button
        type="button"
        role="radio"
        class="segmented-btn"
        class:active={draft.direction === way}
        aria-checked={draft.direction === way}
        onclick={() => (draft.direction = way)}>{$t(`computers.projects.${way}`)}</button
      >
    {/each}
  </div>

  <label class="tick">
    <input type="checkbox" class="checkbox" bind:checked={draft.live} />
    <span>{$t("computers.projects.live_label")}<small>{$t("computers.projects.live_hint")}</small></span>
  </label>

  <details>
    <summary>{$t("computers.projects.more")}</summary>
    <div class="extra">
      <label class="field">
        <span class="field-label">{$t("computers.projects.name")}</span>
        <input class="input" type="text" maxlength="80" bind:value={draft.name} />
      </label>
      <label class="tick">
        <input type="checkbox" class="checkbox" bind:checked={draft.env} />
        <span>{$t("computers.projects.env")}<small>{$t("computers.projects.env_hint")}</small></span>
      </label>
      <label class="tick">
        <input type="checkbox" class="checkbox" bind:checked={draft.gitignored} />
        <span>{$t("computers.projects.gitignored")}<small>{$t("computers.projects.gitignored_hint")}</small></span>
      </label>
      <label class="field">
        <span class="field-label">{$t("computers.projects.skip")}</span>
        <textarea class="input" rows="3" dir="ltr" spellcheck="false" placeholder="*.log&#10;data/" bind:value={extra}></textarea>
        <span class="field-hint">{$t("computers.projects.skip_hint")}</span>
      </label>
    </div>
  </details>

  {#if error}<p class="field-error" role="alert">{error}</p>{/if}
  {#snippet actions()}
    <button type="button" class="btn btn-secondary" onclick={() => (isOpen = false)}>{$t("computers.cancel")}</button>
    <button class="btn btn-primary" disabled={saving || !draft.local || !draft.pin || !draft.remote.trim()}>
      {project ? $t("computers.save") : $t("computers.projects.continue")}
    </button>
  {/snippet}
</Sheet>

<style>
  .extra {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin-top: var(--space-3);
  }

  .line {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .line .input,
  .path {
    flex: 1;
    min-width: 0;
  }

  .path {
    overflow: hidden;
    font-size: var(--text-base);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .path.none {
    color: var(--text-dim);
  }

  .tick {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
    font-size: var(--text-base);
  }

  .tick span {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  small {
    color: var(--text-dim);
    font-size: var(--text-sm);
    line-height: var(--leading-sm);
    text-wrap: pretty;
  }

  summary {
    color: var(--text-muted);
    font-size: var(--text-sm);
    cursor: pointer;
  }

  textarea {
    height: auto;
    padding: 6px 10px;
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    resize: vertical;
  }

  .field-error {
    margin: 0;
  }
</style>
