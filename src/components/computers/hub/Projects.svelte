<script lang="ts">
  import { t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import type { Hub } from "$lib/computers/hub.svelte";
  import type { LinkState, Project } from "$lib/computers/types";
  import Ask from "../Ask.svelte";
  import CIcon from "../CIcon.svelte";
  import ProjectCard from "./ProjectCard.svelte";
  import ProjectForm from "./ProjectForm.svelte";
  import Review from "./Review.svelte";

  let { hub, state: now, onhome }: { hub: Hub; state: LinkState; onhome: () => void } = $props();

  let computers = $derived(now.computers.filter((c) => c.known));
  let editing = $state.raw<Project | null>(null);
  let forming = $state(false);
  let chosen = $state.raw<Project | null>(null);
  let reviewing = $state(false);
  let removing = $state(false);

  function form(project: Project | null) {
    editing = project;
    forming = true;
  }

  function review(project: Project) {
    chosen = project;
    reviewing = true;
  }
</script>

{#if hub.projects && hub.projects.length > 0}
  <div class="bar">
    <button class="btn btn-primary" onclick={() => form(null)}><CIcon name="plus" />{$t("computers.projects.new")}</button>
  </div>
  <ul class="grid">
    {#each hub.projects as project (project.id)}
      <ProjectCard
        {hub}
        {project}
        onreview={() => review(project)}
        onedit={() => form(project)}
        onremove={() => ((chosen = project), (removing = true))}
      />
    {/each}
  </ul>
{:else if hub.projects}
  <section class="empty">
    <CIcon name="both" size={34} />
    <h2>{$t("computers.projects.empty")}</h2>
    <ul>
      {#each ["changed", "safe", "git"] as line (line)}<li><CIcon name="check" />{$t(`computers.projects.empty_${line}`)}</li>{/each}
    </ul>
    {#if computers.length > 0}
      <button class="btn btn-primary" onclick={() => form(null)}><CIcon name="plus" />{$t("computers.projects.new")}</button>
    {:else}
      <p>{$t("computers.projects.connect_first")}</p>
      <button class="btn btn-secondary" onclick={onhome}>{$t("computers.projects.go_connect")}</button>
    {/if}
  </section>
{/if}

<ProjectForm {hub} project={editing} {computers} bind:isOpen={forming} onsaved={(project) => !editing && review(project)} />

{#if chosen}
  <Review {hub} project={chosen} bind:isOpen={reviewing} />
  <Ask
    bind:isOpen={removing}
    title={$t("computers.projects.ask_remove", { name: chosen.name })}
    body={$t("computers.projects.remove_hint")}
    yes={$t("computers.projects.remove")}
    danger
    onyes={() => void hub.act(api.removeProject(chosen!.id)).then(() => hub.list())}
  />
{/if}

<style>
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(340px, 1fr));
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .bar {
    display: flex;
    justify-content: flex-end;
  }

  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-7) var(--space-5);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
    color: var(--text-dim);
    text-align: center;
  }

  .empty h2 {
    margin: 0;
    color: var(--text);
    font-size: var(--text-lg);
    font-weight: 600;
    text-wrap: balance;
  }

  .empty ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    max-width: 460px;
    margin: 0;
    padding: 0;
    color: var(--text-muted);
    list-style: none;
    text-align: start;
  }

  .empty li {
    display: flex;
    gap: var(--space-2);
    line-height: var(--leading-base);
  }

  .empty li :global(svg) {
    margin-top: 2px;
    color: var(--success);
  }

  .empty p {
    margin: 0;
  }

  @media (max-width: 760px) {
    .grid {
      grid-template-columns: 1fr;
    }
  }
</style>
