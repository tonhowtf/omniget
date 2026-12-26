<script lang="ts">
  import { t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import type { Hub } from "$lib/computers/hub.svelte";
  import { PERMISSIONS, type Access, type Permissions } from "$lib/computers/types";
  import Allowed from "../Allowed.svelte";
  import Sheet from "../Sheet.svelte";

  let { hub, pin, isOpen = $bindable(false) }: { hub: Hub; pin: string; isOpen?: boolean } = $props();

  const ACCESS: Access[] = ["ask", "always", "never"];
  let computer = $derived(hub.state?.computers.find((c) => c.pin === pin) ?? null);

  function choose(access: Access) {
    if (!computer || !hub.state) return;
    const nothing = PERMISSIONS.every((p) => !computer!.permissions[p]);
    const permissions = access === "always" && nothing ? hub.state.settings.permissions : undefined;
    void hub.change(api.change(pin, permissions ? { access, permissions } : { access }));
  }

  function first(field: HTMLInputElement, chosen: boolean) {
    const update = (on: boolean) => field.toggleAttribute("autofocus", on);
    update(chosen);
    return { update };
  }

  function allow(permissions: Permissions) {
    void hub.change(api.change(pin, { permissions }));
  }
</script>

<Sheet bind:isOpen title={$t("computers.trust.title", { name: computer?.name ?? "" })}>
  {#if computer}
    <div role="radiogroup" aria-label={$t("computers.home.trust")} class="choices">
      {#each ACCESS as access (access)}
        <label class:chosen={computer.access === access}>
          <input
            type="radio"
            name="trust"
            value={access}
            checked={computer.access === access}
            onchange={() => choose(access)}
            use:first={computer.access === access}
          />
          <span>
            <strong>{$t(`computers.trust.${access}`)}</strong>
            <small>{$t(`computers.trust.${access}_hint`)}</small>
          </span>
        </label>
      {/each}
    </div>
    {#if computer.access === "always"}
      <Allowed value={computer.permissions} open onchange={allow} />
    {/if}
  {/if}
  {#snippet actions()}
    <button class="btn btn-primary" onclick={() => (isOpen = false)}>{$t("computers.done")}</button>
  {/snippet}
</Sheet>

<style>
  .choices {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  label {
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background: var(--fill-1);
    cursor: pointer;
  }

  label.chosen {
    background: var(--accent-soft);
  }

  label:focus-within {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  input {
    margin: 3px 0 0;
    accent-color: var(--accent);
    outline: none;
  }

  span {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  strong {
    font-weight: 600;
  }

  small {
    color: var(--text-muted);
    font-size: var(--text-sm);
    line-height: var(--leading-sm);
    text-wrap: pretty;
  }
</style>
