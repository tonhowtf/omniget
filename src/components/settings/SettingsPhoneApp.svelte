<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { onDestroy, onMount } from "svelte";
  import { t } from "$lib/i18n";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import { errorText } from "$lib/canvas/floors/api";
  import { countdownText, pairOutcome, qrDataUrl, type PhonePairing } from "$lib/phone-app";
  import SettingRow from "./rebrand/SettingRow.svelte";
  import SettingGroup from "./rebrand/SettingGroup.svelte";

  type PhoneStatus = {
    enabled: boolean;
    running: boolean;
    port: number;
    hosts: string[];
    name: string;
    fingerprint: string | null;
    advertised: boolean;
    error: string | null;
    devices: number;
    pairing: PhonePairing | null;
  };
  type PairOpen = { qrSvg: string; digits: string; expiresAt: number; attemptsLeft: number };
  type PhoneDevice = { id: string; name: string; platform: string; pairedAt: number };

  let status = $state<PhoneStatus | null>(null);
  let devices = $state<PhoneDevice[]>([]);
  let pair = $state<PairOpen | null>(null);
  let pairNote = $state<"" | "expired" | "voided">("");
  let now = $state(Date.now());
  let busy = $state(false);
  let reqSeq = 0;
  let timer: ReturnType<typeof setInterval> | null = null;
  let unlisten: UnlistenFn | null = null;

  const qrSrc = $derived(pair ? qrDataUrl(pair.qrSvg) : "");
  const remaining = $derived(pair ? countdownText(pair.expiresAt, now) : "");

  onMount(() => {
    void refresh();
    void (async () => {
      try {
        unlisten = await listen("phone-changed", () => void refresh());
      } catch {
        unlisten = null;
      }
    })();
  });

  onDestroy(() => {
    stopTimer();
    unlisten?.();
    unlisten = null;
    if (pair) void invoke("phone_pair_close").catch(() => {});
  });

  function stopTimer() {
    if (timer) clearInterval(timer);
    timer = null;
  }

  function startTimer() {
    stopTimer();
    now = Date.now();
    timer = setInterval(() => {
      now = Date.now();
      if (pair && now >= pair.expiresAt) endPair("expired");
    }, 1000);
  }

  function endPair(note: "" | "expired" | "voided") {
    pair = null;
    pairNote = note;
    stopTimer();
  }

  async function refresh() {
    const id = ++reqSeq;
    try {
      const [s, list] = await Promise.all([
        invoke<PhoneStatus>("phone_status"),
        invoke<PhoneDevice[]>("phone_devices"),
      ]);
      if (id !== reqSeq) return;
      const before = devices.length;
      status = s;
      devices = list;
      if (!pair) return;
      const outcome = pairOutcome(s.pairing, list.length > before, Date.now());
      if (outcome === "paired") {
        endPair("");
        showToast("success", $t("phoneApp.pairedToast") as string);
      } else if (outcome === "open" && s.pairing) {
        pair = { ...pair, attemptsLeft: s.pairing.attemptsLeft };
      } else if (outcome !== "open") {
        endPair(outcome);
      }
    } catch {
      if (id !== reqSeq) return;
      status = null;
    }
  }

  async function toggle(on: boolean) {
    if (busy) return;
    busy = true;
    try {
      await invoke<PhoneStatus>("phone_set_enabled", { on });
      if (!on) endPair("");
    } catch (e) {
      showToast("error", errorText(e));
    } finally {
      busy = false;
      await refresh();
    }
  }

  async function openPair() {
    if (busy) return;
    busy = true;
    try {
      pair = await invoke<PairOpen>("phone_pair_open");
      pairNote = "";
      startTimer();
    } catch (e) {
      showToast("error", errorText(e));
    } finally {
      busy = false;
    }
  }

  async function closePair() {
    endPair("");
    try {
      await invoke("phone_pair_close");
    } catch (e) {
      showToast("error", errorText(e));
    }
  }

  async function revoke(device: PhoneDevice) {
    try {
      await invoke<boolean>("phone_device_revoke", { id: device.id });
      showToast("success", $t("phoneApp.revokedToast") as string);
    } catch (e) {
      showToast("error", errorText(e));
    }
    await refresh();
  }
</script>

<SettingGroup id="phone" icon="plug" title={$t("phoneApp.title") as string} description={$t("phoneApp.intro") as string}>
  <SettingRow id="phone-app-enabled" label={$t("phoneApp.toggle")} help={$t("phoneApp.toggleHint")}>
    {#snippet control({ id, describedBy })}
      <button
        {id}
        type="button"
        class="toggle"
        class:on={!!status?.running}
        role="switch"
        aria-checked={!!status?.running}
        aria-labelledby={`${id}-label`}
        aria-describedby={describedBy}
        disabled={busy || !status}
        onclick={() => toggle(!status?.running)}
      >
        <span class="toggle-knob"></span>
      </button>
    {/snippet}
  </SettingRow>

  {#if status?.error && !status.running}
    <p class="state" role="alert"><bdi>{errorText(status.error)}</bdi></p>
  {/if}

  {#if status?.running}
    <div class="block">
      <div class="row">
        <span class="meta">
          <span>{$t("phoneApp.address")}</span>
          {#if status.hosts.length > 0}
            <small class="mono"><bdi>{status.hosts.map((h) => `${h}:${status?.port}`).join(" · ")}</bdi></small>
          {:else}
            <small>{$t("phoneApp.noNetwork")}</small>
          {/if}
          <small>{status.advertised ? $t("phoneApp.advertisedYes") : $t("phoneApp.advertisedNo")}</small>
        </span>
        {#if !pair}
          <button type="button" class="btn btn-primary btn-sm" disabled={busy || status.hosts.length === 0} onclick={openPair}>
            {$t("phoneApp.pairButton")}
          </button>
        {/if}
      </div>

      {#if pairNote === "expired"}
        <p class="state" role="status">{$t("phoneApp.expired")}</p>
      {:else if pairNote === "voided"}
        <p class="state" role="status">{$t("phoneApp.voided")}</p>
      {/if}

      {#if pair}
        <div class="pair">
          <img class="qr" src={qrSrc} alt={$t("phoneApp.qrAlt") as string} width="200" height="200" />
          <div class="pair-side">
            <p class="state">{$t("phoneApp.pairHint")}</p>
            <p class="code-box" role="status">
              <span>{$t("phoneApp.digitsLabel")}</span>
              <strong class="mono"><bdi>{pair.digits}</bdi></strong>
            </p>
            <p class="state" aria-live="off">
              {$t("phoneApp.expiresIn", { time: remaining })} · {$t("phoneApp.attemptsLeft", { count: pair.attemptsLeft })}
            </p>
            <div class="actions">
              <button type="button" class="btn btn-secondary btn-sm" disabled={busy} onclick={openPair}>
                {$t("phoneApp.newCode")}
              </button>
              <button type="button" class="btn btn-secondary btn-sm" onclick={closePair}>
                {$t("phoneApp.done")}
              </button>
            </div>
          </div>
        </div>
      {/if}
    </div>
  {/if}

  <div class="block">
    <span class="section-title">{$t("phoneApp.pairedTitle")}</span>
    {#if devices.length === 0}
      <p class="state">{$t("phoneApp.noPhones")}</p>
    {:else}
      {#each devices as device (device.id)}
        <div class="item">
          <span class="meta">
            <bdi>{device.name}</bdi>
            <small>
              <bdi>{device.platform}</bdi> ·
              {$t("phoneApp.pairedOn", { date: new Date(device.pairedAt).toLocaleDateString() })}
            </small>
          </span>
          <button type="button" class="btn btn-secondary btn-sm" onclick={() => revoke(device)}>
            {$t("phoneApp.revoke")}
          </button>
        </div>
      {/each}
    {/if}
  </div>
</SettingGroup>

<style>
  .block {
    border-block-start: 1px solid var(--separator);
    padding-block: var(--space-2);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }
  .section-title {
    font-size: var(--text-base);
    color: var(--text);
    font-weight: 500;
  }
  .meta {
    display: flex;
    flex-direction: column;
    min-inline-size: 0;
    font-size: var(--text-sm);
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .meta small {
    color: var(--text-muted);
    font-size: var(--text-xs, var(--text-sm));
  }
  .mono {
    font-family: var(--font-mono);
    overflow-wrap: anywhere;
  }
  .pair {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: var(--space-3);
  }
  .pair-side {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    flex: 1 1 14rem;
    min-inline-size: 0;
  }
  .qr {
    inline-size: 200px;
    block-size: 200px;
    background: #fff;
    border-radius: 8px;
    padding: 6px;
    box-sizing: content-box;
  }
  .code-box {
    margin: 0;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--text-sm);
    color: var(--text);
  }
  .code-box strong {
    font-size: 1.4rem;
    letter-spacing: 0.18em;
  }
  .state {
    margin: 0;
    padding-block: var(--space-1);
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding-block: var(--space-1);
    border-block-start: 1px solid var(--separator);
  }
  .actions {
    display: flex;
    gap: var(--space-1);
    flex-wrap: wrap;
  }
</style>
