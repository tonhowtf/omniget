<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import { Hub } from "$lib/computers/hub.svelte";
  import { visibleInterval } from "$lib/visibility";
  import CIcon from "#components/computers/CIcon.svelte";
  import Access from "#components/computers/hub/Access.svelte";
  import Nearby from "#components/computers/hub/Nearby.svelte";
  import Projects from "#components/computers/hub/Projects.svelte";
  import DevShell from "#components/devtools/DevShell.svelte";

  const TABS = ["home", "projects", "access"] as const;
  const FRESH = 4000;

  const hub = new Hub();
  let tab = $derived(TABS.find((id) => id === page.params.tab) ?? "home");
  let now = $derived(hub.state);

  onMount(() => {
    void hub.open();
    const stop = api.onLink((event) => hub.happened(event));
    const rest = visibleInterval(() => void hub.refresh(), FRESH, { runOnVisible: true });
    return () => {
      stop();
      rest();
      hub.close();
    };
  });

  function pick(id: (typeof TABS)[number]) {
    void goto(id === "home" ? "/computers" : `/computers/${id}`, { replace: true, reset: false });
  }
</script>

<svelte:head><title>{$t("computers.title")}</title></svelte:head>

<DevShell icon="computers" title={$t("computers.title")} subtitle={$t("computers.subtitle")}>
  <div class="segmented dv-tabs" role="tablist" aria-label={$t("computers.title")}>
    {#each TABS as id (id)}
      <button type="button" role="tab" class="segmented-btn" class:active={tab === id} aria-selected={tab === id} onclick={() => pick(id)}>
        {$t(`computers.tab_${id}`)}
      </button>
    {/each}
  </div>

  {#if now?.halted}
    <div class="notice notice-warning" role="status">
      <CIcon name="shield" />
      <span class="notice-body">{$t("computers.home.halted")}</span>
      <button class="btn btn-secondary btn-sm" onclick={() => void hub.act(api.halt(false)).then(() => hub.refresh())}>
        {$t("computers.access.resume")}
      </button>
    </div>
  {/if}

  {#each now?.hosting ?? [] as session (session.id)}
    <div class="notice notice-danger" role="status">
      <CIcon name="monitor" />
      <span class="notice-body">
        {$t(session.grant.input ? "computers.guests.controls" : "computers.guests.sees", { name: session.name })}
      </span>
      <button class="btn btn-secondary btn-sm" onclick={() => void hub.act(api.guests(null))}>{$t("computers.home.details")}</button>
      <button class="btn btn-destructive btn-sm" onclick={() => void hub.act(api.kick(session.id))}>{$t("computers.session.disconnect")}</button>
    </div>
  {/each}

  {#if now}
    <div class="dv-stack" role="tabpanel" aria-label={$t(`computers.tab_${tab}`)}>
      {#if tab === "projects"}
        <Projects {hub} state={now} onhome={() => pick("home")} />
      {:else if tab === "access"}
        <Access {hub} state={now} />
      {:else}
        <Nearby {hub} state={now} />
      {/if}
    </div>
  {:else if hub.why}
    <div class="notice notice-danger" role="alert">
      <CIcon name="warning" />
      <span class="notice-body">{hub.why}</span>
      <button class="btn btn-secondary btn-sm" onclick={() => void hub.open()}>{$t("computers.projects.again")}</button>
    </div>
  {:else}
    <span class="spinner" aria-hidden="true"></span>
  {/if}
</DevShell>
