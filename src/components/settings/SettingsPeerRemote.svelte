<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { onDestroy, onMount } from "svelte";
  import { t } from "$lib/i18n";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import { errorText } from "$lib/canvas/floors/api";
  import SettingRow from "./rebrand/SettingRow.svelte";
  import Subgroup from "./ai/Subgroup.svelte";

  type InterfaceOption = { ip: string; kind: string };
  type Endpoint = { kind: string; url: string };
  type RemoteStatus = {
    running: boolean;
    bindIp: string;
    port: number;
    bound: string | null;
    interfaces: InterfaceOption[];
    endpoints: Endpoint[];
    devices: number;
    privateOnly: boolean;
    tls?: { pin?: string } | null;
  };
  type DesktopPerms = {
    os: string;
    accessibility: boolean;
    screenRecording: boolean;
    guide: string[];
  };
  type HostPayload = {
    host: RemoteStatus;
    killSwitch: boolean;
    desktopPermissions: DesktopPerms;
    hostname: string;
  };
  type PairCode = { code: string; scope: string; label?: string | null; expiresAt: string };
  type DiscoveredPeer = {
    hostname: string;
    os: string;
    arch: string;
    ip: string;
    port: number;
    baseUrl: string;
    pin: string;
    version: string;
  };
  type PeerView = {
    id: string;
    name: string;
    baseUrl: string;
    pin: string;
    scope: string;
    hostname?: string | null;
    os?: string | null;
    arch?: string | null;
    pairedAt: string;
    lastSeenMs?: number | null;
  };
  type ActivityEvent = { deviceName: string; area: string; op: string; atMs: number };

  let hostInfo = $state<HostPayload | null>(null);
  let peers = $state<PeerView[]>([]);
  let discovered = $state<DiscoveredPeer[]>([]);
  let pairCode = $state<PairCode | null>(null);
  let selectedIp = $state("");
  let pairUrl = $state("");
  let pairSecret = $state("");
  let pairName = $state("");
  let pairPin = $state("");
  let rtts = $state<Record<string, number>>({});
  let lastActivity = $state<ActivityEvent | null>(null);
  let busy = $state(false);
  let discovering = $state(false);
  let reqSeq = 0;

  let unlisteners: UnlistenFn[] = [];

  const preferredIp = $derived.by(() => {
    const ifaces = hostInfo?.host.interfaces ?? [];
    if (selectedIp && ifaces.some((i) => i.ip === selectedIp)) return selectedIp;
    const lan = ifaces.find((i) => i.kind === "lan") ?? ifaces.find((i) => i.kind === "tailscale") ?? ifaces[0];
    return lan?.ip ?? hostInfo?.host.bindIp ?? "127.0.0.1";
  });

  onMount(() => {
    void refresh();
    void (async () => {
      try {
        const u1 = await listen<ActivityEvent>("peer://activity", (ev) => {
          lastActivity = ev.payload;
        });
        const u2 = await listen<{ active: boolean }>("peer://kill-switch", (ev) => {
          if (hostInfo) hostInfo = { ...hostInfo, killSwitch: ev.payload.active };
        });
        unlisteners = [u1, u2];
      } catch {
        unlisteners = [];
      }
    })();
  });

  onDestroy(() => {
    for (const u of unlisteners) u();
    unlisteners = [];
  });

  async function refresh() {
    const id = ++reqSeq;
    try {
      const [h, list] = await Promise.all([
        invoke<HostPayload>("peer_host_status"),
        invoke<PeerView[]>("peer_list"),
      ]);
      if (id !== reqSeq) return;
      hostInfo = h;
      peers = list;
      if (!selectedIp && h.host.bindIp) selectedIp = h.host.bindIp;
    } catch {
      if (id !== reqSeq) return;
      hostInfo = null;
    }
  }

  async function toggleHost(on: boolean) {
    if (busy) return;
    busy = true;
    try {
      if (on) {
        await invoke("peer_host_start", { bindIp: preferredIp, port: null });
      } else {
        await invoke("peer_host_stop");
        pairCode = null;
      }
      await refresh();
    } catch (e) {
      showToast("error", errorText(e));
    } finally {
      busy = false;
    }
  }

  async function toggleKillSwitch(on: boolean) {
    if (busy) return;
    busy = true;
    try {
      const active = await invoke<boolean>("peer_kill_switch_set", { on });
      if (hostInfo) hostInfo = { ...hostInfo, killSwitch: active };
    } catch (e) {
      showToast("error", errorText(e));
    } finally {
      busy = false;
    }
  }

  async function generateCode() {
    if (busy) return;
    busy = true;
    try {
      pairCode = await invoke<PairCode>("peer_host_pair_code", { scope: "drive", label: null });
    } catch (e) {
      showToast("error", errorText(e));
    } finally {
      busy = false;
    }
  }

  async function refreshPerms() {
    try {
      const desktopPermissions = await invoke<DesktopPerms>("peer_desktop_permissions");
      if (hostInfo) hostInfo = { ...hostInfo, desktopPermissions };
    } catch (e) {
      showToast("error", errorText(e));
    }
  }

  async function discover() {
    if (discovering) return;
    discovering = true;
    try {
      discovered = await invoke<DiscoveredPeer[]>("peer_discover", { timeoutMs: 1200 });
    } catch (e) {
      showToast("error", errorText(e));
    } finally {
      discovering = false;
    }
  }

  function pickDiscovered(d: DiscoveredPeer) {
    pairUrl = d.baseUrl;
    pairName = d.hostname;
    pairPin = d.pin;
  }

  async function submitPair() {
    if (busy || !pairUrl.trim() || !pairSecret.trim()) return;
    busy = true;
    try {
      await invoke<PeerView>("peer_pair", {
        url: pairUrl.trim(),
        code: pairSecret.trim(),
        name: pairName.trim() || null,
        pin: pairPin.trim() || null,
      });
      pairSecret = "";
      pairPin = "";
      showToast("success", $t("peerRemote.pairedToast") as string);
      await refresh();
    } catch (e) {
      showToast("error", errorText(e));
    } finally {
      busy = false;
    }
  }

  async function pingPeer(peer: PeerView) {
    try {
      const res = await invoke<{ rttMs?: number }>("peer_ping", { peer: peer.id });
      if (typeof res.rttMs === "number") {
        rtts = { ...rtts, [peer.id]: res.rttMs };
      }
      await refresh();
    } catch (e) {
      showToast("error", errorText(e));
    }
  }

  async function removePeer(peer: PeerView) {
    try {
      await invoke<boolean>("peer_remove", { peer: peer.id });
      await refresh();
    } catch (e) {
      showToast("error", errorText(e));
    }
  }
</script>

<Subgroup
  id="canvas-peer-remote"
  title={$t("peerRemote.title") as string}
  intro={$t("peerRemote.intro") as string}
  settingKey="peerRemote.title"
>
  <SettingRow
    id="peer-host-running"
    label={$t("peerRemote.hostToggle")}
    help={$t("peerRemote.hostHint")}
  >
    {#snippet control({ id, describedBy })}
      <button
        {id}
        type="button"
        class="toggle"
        class:on={!!hostInfo?.host.running}
        role="switch"
        aria-checked={!!hostInfo?.host.running}
        aria-labelledby={`${id}-label`}
        aria-describedby={describedBy}
        disabled={busy || !hostInfo}
        onclick={() => toggleHost(!hostInfo?.host.running)}
      >
        <span class="toggle-knob"></span>
      </button>
    {/snippet}
  </SettingRow>

  {#if hostInfo && hostInfo.host.interfaces.length > 0 && !hostInfo.host.running}
    <SettingRow id="peer-host-iface" label={$t("peerRemote.interface")}>
      {#snippet control({ id })}
        <select {id} class="input-text mono" bind:value={selectedIp}>
          {#each hostInfo?.host.interfaces ?? [] as iface (iface.ip)}
            <option value={iface.ip}>{iface.ip} ({iface.kind})</option>
          {/each}
        </select>
      {/snippet}
    </SettingRow>
  {/if}

  <SettingRow
    id="peer-kill-switch"
    label={$t("peerRemote.killSwitch")}
    help={$t("peerRemote.killSwitchHint")}
  >
    {#snippet control({ id, describedBy })}
      <button
        {id}
        type="button"
        class="toggle"
        class:on={!!hostInfo?.killSwitch}
        role="switch"
        aria-checked={!!hostInfo?.killSwitch}
        aria-labelledby={`${id}-label`}
        aria-describedby={describedBy}
        disabled={busy || !hostInfo}
        onclick={() => toggleKillSwitch(!hostInfo?.killSwitch)}
      >
        <span class="toggle-knob"></span>
      </button>
    {/snippet}
  </SettingRow>

  {#if hostInfo?.host.running}
    <div class="block">
      <div class="row">
        <span class="meta mono">
          <bdi>{hostInfo.host.bound ?? ""}</bdi>
          {#if hostInfo.host.tls?.pin}
            <small><bdi>{hostInfo.host.tls.pin}</bdi></small>
          {/if}
        </span>
        <button type="button" class="btn btn-primary btn-sm" disabled={busy} onclick={generateCode}>
          {$t("peerRemote.generateCode")}
        </button>
      </div>
      {#if pairCode}
        <p class="code-box" role="status">
          <span>{$t("peerRemote.pairCodeLabel")}</span>
          <strong class="mono"><bdi>{pairCode.code}</bdi></strong>
        </p>
      {/if}
    </div>
  {/if}

  {#if hostInfo?.desktopPermissions}
    <div class="block">
      <div class="row">
        <span class="meta">
          {$t("peerRemote.permissionsLabel", {
            accessibility: hostInfo.desktopPermissions.accessibility
              ? ($t("peerRemote.permReady") as string)
              : ($t("peerRemote.permMissing") as string),
            screen: hostInfo.desktopPermissions.screenRecording
              ? ($t("peerRemote.permReady") as string)
              : ($t("peerRemote.permMissing") as string),
          })}
        </span>
        <button type="button" class="btn btn-secondary btn-sm" onclick={refreshPerms}>
          {$t("peerRemote.checkPermissions")}
        </button>
      </div>
    </div>
  {/if}

  {#if lastActivity}
    <p class="state" role="status">
      <bdi>
        {$t("peerRemote.lastActivity", {
          device: lastActivity.deviceName,
          area: lastActivity.area,
          op: lastActivity.op,
        })}
      </bdi>
    </p>
  {/if}

  <div class="block">
    <div class="row">
      <span class="section-title">{$t("peerRemote.pairedTitle")}</span>
      <button type="button" class="btn btn-secondary btn-sm" disabled={discovering} onclick={discover}>
        {discovering ? $t("peerRemote.discovering") : $t("peerRemote.discover")}
      </button>
    </div>

    {#if discovered.length > 0}
      <div class="sublist">
        {#each discovered as d (d.pin)}
          <div class="item">
            <span class="meta">
              <bdi>{d.hostname}</bdi>
              <small class="mono"><bdi>{d.baseUrl} · {d.os}/{d.arch}</bdi></small>
            </span>
            <button type="button" class="btn btn-secondary btn-sm" onclick={() => pickDiscovered(d)}>
              {$t("peerRemote.select")}
            </button>
          </div>
        {/each}
      </div>
    {/if}

    {#if peers.length === 0}
      <p class="state">{$t("peerRemote.noPeers")}</p>
    {:else}
      {#each peers as peer (peer.id)}
        <div class="item">
          <span class="meta">
            <bdi>{peer.name}</bdi>
            <small class="mono">
              <bdi>
                {peer.baseUrl}
                {#if peer.os} · {peer.os}{/if}
                {#if rtts[peer.id] !== undefined} · {rtts[peer.id]}ms{/if}
              </bdi>
            </small>
          </span>
          <div class="actions">
            <button type="button" class="btn btn-secondary btn-sm" onclick={() => pingPeer(peer)}>
              {$t("peerRemote.ping")}
            </button>
            <button type="button" class="btn btn-secondary btn-sm" onclick={() => removePeer(peer)}>
              {$t("peerRemote.remove")}
            </button>
          </div>
        </div>
      {/each}
    {/if}

    <form
      class="pair-form"
      onsubmit={(e) => {
        e.preventDefault();
        void submitPair();
      }}
    >
      <div class="pair-grid">
        <label>
          {$t("peerRemote.urlLabel")}
          <input class="input-text mono" bind:value={pairUrl} placeholder="192.168.1.42:47740" />
        </label>
        <label>
          {$t("peerRemote.codeInputLabel")}
          <input class="input-text mono" bind:value={pairSecret} placeholder="123456" />
        </label>
        <label>
          {$t("peerRemote.nameLabel")}
          <input class="input-text" bind:value={pairName} placeholder="MacBook B" />
        </label>
      </div>
      <div class="buttons">
        <button
          type="submit"
          class="btn btn-primary btn-sm"
          disabled={busy || !pairUrl.trim() || !pairSecret.trim()}
        >
          {$t("peerRemote.pairButton")}
        </button>
      </div>
    </form>
  </div>
</Subgroup>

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
  .code-box {
    margin: 0;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--text-sm);
    color: var(--text);
  }
  .code-box strong {
    font-size: 1.1rem;
    letter-spacing: 0.14em;
  }
  .state {
    margin: 0;
    padding-block: var(--space-1);
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .sublist {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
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
  }
  .pair-form {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding-block-start: var(--space-2);
    border-block-start: 1px solid var(--separator);
  }
  .pair-grid {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .pair-grid label {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    flex: 1 1 10rem;
    min-inline-size: 0;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
  }
</style>
