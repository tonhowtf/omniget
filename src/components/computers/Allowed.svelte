<script lang="ts">
  import { t } from "$lib/i18n";
  import { ALL, PERMISSIONS, VIEW, type Permission, type Permissions } from "$lib/computers/types";

  let {
    value,
    open = false,
    onchange,
  }: { value: Permissions; open?: boolean; onchange: (value: Permissions) => void } = $props();

  let detailed = $state(false);
  const equal = (a: Permissions, b: Permissions) => PERMISSIONS.every((p) => a[p] === b[p]);
  let preset = $derived(equal(value, ALL) ? "full" : equal(value, VIEW) ? "view" : "custom");
  let shown = $derived(open || detailed || preset === "custom");

  function flip(permission: Permission) {
    onchange({ ...value, [permission]: !value[permission] });
  }
</script>

<div class="allowed">
  <div class="segmented segmented-fill" role="group" aria-label={$t("computers.allowed.title")}>
    <button class="segmented-btn" class:active={preset === "full"} aria-pressed={preset === "full"} onclick={() => onchange(ALL)}>
      {$t("computers.allowed.full")}
    </button>
    <button class="segmented-btn" class:active={preset === "view"} aria-pressed={preset === "view"} onclick={() => onchange(VIEW)}>
      {$t("computers.allowed.view")}
    </button>
    <button class="segmented-btn" class:active={shown && preset === "custom"} aria-pressed={preset === "custom"} aria-expanded={shown} onclick={() => (detailed = !detailed)}>
      {$t("computers.allowed.choose")}
    </button>
  </div>
  {#if shown}
    <ul class="group">
      {#each PERMISSIONS as permission (permission)}
        <li class="group-row">
          <span class="group-row-content" id="allowed-{permission}">
            <span class="group-row-title">{$t(`computers.allowed.${permission}`)}</span>
            <span class="group-row-sub">{$t(`computers.allowed.${permission}_hint`)}</span>
          </span>
          <button
            class="toggle toggle-sm"
            role="switch"
            aria-checked={value[permission]}
            aria-labelledby="allowed-{permission}"
            disabled={permission === "screen"}
            onclick={() => flip(permission)}><span class="toggle-knob"></span></button
          >
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .allowed {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .group-row {
    min-height: 34px;
  }
</style>
