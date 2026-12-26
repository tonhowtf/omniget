<script lang="ts">
  import { t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import { explain } from "$lib/computers/explain";
  import { shownPixels } from "$lib/computers/names";
  import { closest } from "$lib/computers/pointer";
  import { isMac } from "$lib/platform";
  import type { Remote } from "$lib/computers/session.svelte";
  import type { Combo, PowerAction, Quality } from "$lib/computers/types";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import Popup from "#components/tube/cards/Popup.svelte";
  import CIcon, { type CIconName } from "../CIcon.svelte";

  let {
    remote,
    full,
    busy = $bindable(false),
    onfull,
    onports,
    onabout,
    onpower,
  }: {
    remote: Remote;
    full: boolean;
    busy?: boolean;
    onfull: () => void;
    onports: () => void;
    onabout: () => void;
    onpower: (action: PowerAction) => void;
  } = $props();

  type MenuName = "keys" | "screen" | "more";
  let menu = $state<MenuName | null>(null);
  let anchors = $state<Record<MenuName, HTMLButtonElement | undefined>>({
    keys: undefined,
    screen: undefined,
    more: undefined,
  });

  const PENS = ["#ff3b30", "#ffcc00", "#34c759", "#0a84ff"];
  const QUALITIES: Quality[] = ["best", "balanced", "fast"];

  let live = $derived(remote.phase === "live");
  let mac = $derived(remote.os === "macos");
  let combos = $derived<Combo[]>(
    mac
      ? ["taskManager", "start", "switchApp", "showDesktop", "closeWindow", "printScreen"]
      : [
          ...(remote.os === "windows" ? (["ctrlAltDel"] as const) : []),
          "taskManager",
          "start",
          "switchApp",
          "showDesktop",
          "closeWindow",
          "files",
          "run",
          "printScreen",
        ],
  );
  let swaps = $derived(isMac() !== mac);
  let sizes = $derived(remote.sizes?.display === remote.display ? remote.sizes : null);

  $effect(() => {
    busy = menu !== null;
  });

  function toggle(name: MenuName) {
    menu = menu === name ? null : name;
    if (menu === "screen") remote.askSizes();
  }

  function resize(chosen: string) {
    if (!sizes) return;
    const size = chosen === "window" ? closest(sizes.sizes, remote.room) : sizes.sizes.find((s) => shownPixels(s) === chosen);
    remote.resize(size ?? null);
  }

  function pick(run: () => void) {
    menu = null;
    run();
  }

  function files() {
    const pin = remote.session?.pin;
    if (pin) api.openFiles(pin).catch((e) => showToast("error", explain(e)));
  }
</script>

{#snippet item(icon: CIconName | null, label: string, run: () => void, allowed = true, danger = false)}
  <button
    class="menu-item"
    class:destructive={danger}
    role="menuitem"
    disabled={!allowed}
    title={allowed ? undefined : $t("computers.says.not_in_session")}
    onclick={() => pick(run)}
  >
    {#if icon}<CIcon name={icon} />{/if}{label}
  </button>
{/snippet}

{#snippet choice(role: "menuitemradio" | "menuitemcheckbox", label: string, on: boolean, run: () => void, allowed = true, why = "computers.says.not_in_session")}
  <button
    class="menu-item"
    {role}
    aria-checked={on}
    disabled={!allowed}
    title={allowed ? undefined : $t(why)}
    onclick={() => pick(run)}
  >
    <span class="tick">{#if on}<CIcon name="check" size={14} />{/if}</span>{label}
  </button>
{/snippet}

{#snippet tool(name: MenuName, icon: CIconName, label: string)}
  <button
    bind:this={anchors[name]}
    class="btn btn-ghost btn-sm"
    aria-haspopup="menu"
    aria-expanded={menu === name}
    title={label}
    disabled={!live}
    onclick={() => toggle(name)}
  >
    <CIcon name={icon} /><span class="word">{label}</span>
  </button>
{/snippet}

{#snippet tag(kind: string, label: string)}
  <span class="tag {kind}" title={label}>{label}</span>
{/snippet}

<header class="bar" class:floating={full}>
  <div class="who">
    <span class="dot" class:on={live} aria-hidden="true"></span>
    <strong dir="auto">{remote.name}</strong>
    {#if live && remote.latency !== null}
      <span class="ms" title={$t("computers.session.latency")}>{$t("computers.session.ms", { ms: remote.latency })}</span>
    {/if}
    {#if remote.recording}{@render tag("tag-danger", $t("computers.session.recording"))}{/if}
    {#if remote.host.privacy}{@render tag("tag-info", $t("computers.session.hidden_there"))}{/if}
    {#if remote.blocked}{@render tag("tag-info", $t("computers.session.blocked_there"))}{/if}
  </div>

  {#if remote.displays.length > 1 && live}
    <div class="segmented" role="group" aria-label={$t("computers.session.screens")}>
      {#each remote.displays as display, i (display.index)}
        <button
          class="segmented-btn"
          class:active={display.index === remote.display}
          aria-pressed={display.index === remote.display}
          title={display.name}
          onclick={() => remote.show(display.index)}>{i + 1}</button
        >
      {/each}
    </div>
  {/if}

  <div class="tools">
    {#if remote.pen}
      <div class="pens" role="group" aria-label={$t("computers.session.draw")}>
        {#each PENS as color (color)}
          <button
            class="pen"
            class:active={remote.pen === color}
            style:--pen={color}
            aria-pressed={remote.pen === color}
            aria-label={color}
            onclick={() => (remote.pen = color)}
          ></button>
        {/each}
        <button class="btn btn-ghost btn-sm" onclick={() => remote.tell({ t: "clearDrawing" })}>{$t("computers.session.erase")}</button>
        <button
          class="btn btn-secondary btn-sm"
          onclick={() => {
            remote.tell({ t: "clearDrawing" });
            remote.pen = null;
          }}>{$t("computers.session.stop_drawing")}</button
        >
      </div>
    {:else}
      {@render tool("keys", "keyboard", $t("computers.session.keys"))}
      {@render tool("screen", "monitor", $t("computers.session.screen"))}
      <button
        class="btn btn-ghost btn-sm"
        title={$t("computers.files.title")}
        disabled={!live || !remote.grant.files}
        onclick={files}
      >
        <CIcon name="folder" /><span class="word">{$t("computers.files.title")}</span>
      </button>
      <button
        class="btn btn-ghost btn-sm"
        class:chosen={remote.panel === "chat"}
        aria-pressed={remote.panel === "chat"}
        title={$t("computers.session.chat")}
        disabled={!live || remote.alone}
        onclick={() => remote.open("chat")}
      >
        <CIcon name="chat" /><span class="word">{$t("computers.session.chat")}</span>
        {#if remote.unread > 0}<span class="badge badge-danger">{remote.unread}</span>{/if}
      </button>
      <button
        class="btn btn-tinted btn-sm"
        class:chosen={remote.panel === "ai"}
        aria-pressed={remote.panel === "ai"}
        title={$t("computers.ai.title")}
        disabled={!live || remote.alone}
        onclick={() => remote.open("ai")}
      >
        <CIcon name="spark" /><span class="word">{$t("computers.ai.title")}</span>
      </button>
      {@render tool("more", "more", $t("computers.session.more"))}
    {/if}
    <button
      class="btn btn-ghost btn-sm btn-icon"
      aria-label={full ? $t("computers.session.leave_full") : $t("computers.session.full")}
      title={full ? $t("computers.session.leave_full") : $t("computers.session.full")}
      onclick={onfull}
    >
      <CIcon name={full ? "shrink" : "expand"} />
    </button>
    <button class="btn btn-destructive btn-sm" onclick={() => remote.quit()}>{$t("computers.session.disconnect")}</button>
  </div>
</header>

{#if menu === "keys"}
  <Popup anchor={anchors.keys ?? null} class="popover" label={$t("computers.session.keys")} onclose={() => (menu = null)}>
    {#each combos as combo (combo)}
      {@render item(null, $t(`computers.combo.${mac ? "mac_" : ""}${combo}`), () => remote.combo(combo), remote.controls)}
    {/each}
    <div class="menu-separator"></div>
    <p class="menu-title">{$t("computers.session.typing")}</p>
    {@render choice("menuitemradio", $t("computers.session.typing_text"), remote.prefs.mode === "text", () =>
      remote.prefer({ mode: "text" }),
    )}
    {@render choice("menuitemradio", $t("computers.session.typing_keys"), remote.prefs.mode === "keys", () =>
      remote.prefer({ mode: "keys" }),
    )}
    {#if swaps}
      <div class="menu-separator"></div>
      {@render choice(
        "menuitemcheckbox",
        isMac() ? $t("computers.session.swap_mac") : $t("computers.session.swap_win"),
        remote.prefs.swap,
        () => remote.prefer({ swap: !remote.prefs.swap }),
      )}
    {/if}
  </Popup>
{:else if menu === "screen"}
  <Popup anchor={anchors.screen ?? null} class="popover" label={$t("computers.session.screen")} onclose={() => (menu = null)}>
    <p class="menu-title">{$t("computers.session.quality")}</p>
    {#each QUALITIES as quality (quality)}
      {@render choice("menuitemradio", $t(`computers.session.quality_${quality}`), remote.prefs.quality === quality, () =>
        remote.prefer({ quality }),
      )}
    {/each}
    <div class="menu-separator"></div>
    {@render choice("menuitemradio", $t("computers.session.size_fit"), remote.prefs.fit, () => remote.prefer({ fit: true }))}
    {@render choice("menuitemradio", $t("computers.session.size_real"), !remote.prefs.fit, () => remote.prefer({ fit: false }))}
    <label class="resolution">
      <span>{$t("computers.session.resolution")}</span>
      <select
        class="select"
        disabled={!remote.grant.input || (sizes?.sizes.length ?? 0) < 2}
        title={remote.grant.input ? undefined : $t("computers.says.not_in_session")}
        value={sizes?.changed ? shownPixels(sizes.now) : ""}
        onkeydown={(e) => e.key !== "Escape" && e.stopPropagation()}
        onchange={(e) => {
          const chosen = e.currentTarget.value;
          pick(() => resize(chosen));
        }}
      >
        <option value="">
          {$t("computers.session.resolution_usual")}{sizes && !sizes.changed ? ` · ${shownPixels(sizes.now)}` : ""}
        </option>
        <option value="window">{$t("computers.session.resolution_window")}</option>
        {#each sizes?.sizes ?? [] as size (shownPixels(size))}
          <option value={shownPixels(size)}>{shownPixels(size)}</option>
        {/each}
      </select>
    </label>
    <div class="menu-separator"></div>
    {@render choice(
      "menuitemcheckbox",
      $t("computers.session.view_only"),
      !remote.controls,
      () => {
        remote.viewOnly = !remote.viewOnly;
        if (remote.viewOnly) remote.letGo();
      },
      remote.grant.input,
    )}
    {@render choice(
      "menuitemcheckbox",
      $t("computers.session.privacy"),
      remote.host.privacy,
      () => remote.privacy(!remote.host.privacy),
      remote.grant.privacy && (remote.session?.info.privacy ?? false),
    )}
    {@render choice(
      "menuitemcheckbox",
      $t("computers.session.block"),
      remote.blocked,
      () => remote.blockInput(!remote.blocked),
      remote.grant.blockInput && !mac,
    )}
  </Popup>
{:else if menu === "more"}
  <Popup anchor={anchors.more ?? null} class="popover" label={$t("computers.session.more")} onclose={() => (menu = null)}>
    {@render choice(
      "menuitemcheckbox",
      $t("computers.session.sound"),
      remote.prefs.sound && remote.host.audio,
      () => remote.prefer({ sound: !remote.prefs.sound }),
      remote.grant.audio && (remote.session?.info.audio ?? false),
      remote.grant.audio ? "computers.says.no_sound" : undefined,
    )}
    {@render choice(
      "menuitemcheckbox",
      $t("computers.session.clipboard"),
      remote.prefs.clipboard && remote.grant.clipboard,
      () => remote.prefer({ clipboard: !remote.prefs.clipboard }),
      remote.grant.clipboard,
    )}
    <div class="menu-separator"></div>
    {@render item("pen", $t("computers.session.draw"), () => (remote.pen = PENS[0]), remote.grant.input)}
    {@render item("camera", $t("computers.session.shot"), () => void remote.shot())}
    {@render item(
      "record",
      remote.recording ? $t("computers.session.record_stop") : $t("computers.session.record"),
      () => void remote.record(),
      remote.grant.record,
    )}
    {@render item("swap", $t("computers.session.switch"), () => void remote.switchSides())}
    {@render item("plug", $t("computers.ports.open"), onports, remote.grant.tunnel)}
    {@render item("info", $t("computers.about.open"), onabout, remote.grant.input)}
    <div class="menu-separator"></div>
    {#each ["lock", "sleep", "signOut", "restart", "shutDown"] as const as action (action)}
      {@render item(
        action === "lock" ? "lock" : "power",
        $t(`computers.power.${action}`),
        () => (action === "lock" ? remote.power("lock") : onpower(action)),
        remote.grant.power,
        action === "shutDown",
      )}
    {/each}
  </Popup>
{/if}

<style>
  .bar {
    position: relative;
    z-index: 5;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 44px;
    padding: 6px var(--space-3);
    background: var(--pane-bg);
    border-bottom: var(--hairline) solid var(--content-border);
    color: var(--text);
    container-type: inline-size;
  }

  .bar.floating {
    position: absolute;
    inset: 8px 8px auto;
    margin-inline: auto;
    width: fit-content;
    max-width: calc(100% - 16px);
    border: none;
    border-radius: var(--radius-lg);
    box-shadow: var(--elev-3);
    container-type: normal;
  }

  .who {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    flex: 1;
  }

  .who strong {
    min-width: 4em;
    overflow: hidden;
    font-size: var(--text-base);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .who .tag {
    display: block;
    min-width: 2.5em;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .dot {
    width: 8px;
    height: 8px;
    flex: none;
    border-radius: 50%;
    background: var(--text-faint);
  }

  .dot.on {
    background: var(--success);
  }

  .ms {
    flex: none;
    color: var(--text-dim);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }

  .tools,
  .pens {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    flex: none;
  }

  .chosen {
    background: var(--fill-2);
  }

  .pen {
    width: 24px;
    height: 24px;
    padding: 0;
    border: 3px solid transparent;
    border-radius: 50%;
    background: var(--pen) content-box;
    cursor: pointer;
  }

  .pen.active {
    border-color: color-mix(in srgb, var(--pen) 45%, transparent);
  }

  .pen:focus-visible {
    outline: var(--focus-ring);
    outline-offset: var(--focus-ring-offset);
  }

  .tick {
    display: inline-flex;
    width: 14px;
    flex: none;
  }

  .resolution {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 10px 8px;
    font-size: var(--text-base);
  }

  .menu-title {
    margin: 0;
    padding: 4px 10px 2px;
    color: var(--text-dim);
    font-size: var(--text-xs);
    font-weight: 600;
  }

  @container (max-width: 860px) {
    .word {
      display: none;
    }
  }
</style>
