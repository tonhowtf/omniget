<script lang="ts">
  import { locale, t } from "$lib/i18n";
  import { leftToRight, shownPixels, shownSize } from "$lib/computers/names";
  import type { Remote } from "$lib/computers/session.svelte";
  import Sheet from "../Sheet.svelte";

  let { remote, isOpen = $bindable(false) }: { remote: Remote; isOpen?: boolean } = $props();

  const room = (free: number, total: number) =>
    $t("computers.about.free_of", { free: shownSize(free), total: shownSize(total) });

  let rows = $derived.by((): [string, string][] => {
    const about = remote.about;
    const card = remote.session?.info.card;
    if (!about || !card) return [];
    const since = new Date(about.onSinceMs).toLocaleString($locale ?? undefined, { dateStyle: "medium", timeStyle: "short" });
    const found: [string, string][] = [
      [$t("computers.about.system"), about.system],
      [$t("computers.about.user"), about.user],
      [$t("computers.about.processor"), about.processor],
      [$t("computers.about.cores"), String(about.cores)],
      [$t("computers.about.memory"), room(about.memoryFree, about.memory)],
      ...about.disks.map((disk): [string, string] => [
        $t("computers.about.disk", { name: leftToRight(disk.name) }),
        room(disk.free, disk.total),
      ]),
      [$t("computers.session.screens"), remote.displays.map(shownPixels).join(", ")],
      [$t("computers.about.addresses"), about.addresses.join(", ")],
      [$t("computers.about.since"), since],
      ["OmniGet", card.version],
    ];
    return found.filter(([, value]) => value);
  });
</script>

<Sheet bind:isOpen title={$t("computers.about.title", { name: remote.name })}>
  {#if rows.length > 0}
    <dl>
      {#each rows as [label, value] (label)}
        <div>
          <dt>{label}</dt>
          <dd><bdi>{value}</bdi></dd>
        </div>
      {/each}
    </dl>
  {:else}
    <p class="dialog-body" role="status">{$t("computers.session.waiting")}</p>
  {/if}
  {#snippet actions()}
    <button class="btn btn-primary" onclick={() => (isOpen = false)}>{$t("computers.close")}</button>
  {/snippet}
</Sheet>

<style>
  dl {
    margin: 0;
  }

  dl > div {
    display: flex;
    gap: var(--space-4);
    justify-content: space-between;
    padding: 7px 0;
  }

  dl > div + div {
    border-top: var(--hairline) solid var(--separator);
  }

  dt {
    flex: none;
    max-width: 45%;
    color: var(--text-dim);
  }

  dd {
    min-width: 0;
    margin: 0;
    overflow-wrap: anywhere;
    text-align: end;
    user-select: text;
    -webkit-user-select: text;
  }
</style>
