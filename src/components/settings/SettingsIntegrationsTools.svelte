<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { open as openExternal } from "@tauri-apps/plugin-shell";
  import { t } from "$lib/i18n";
  import { showToast } from "$lib/stores/toast-store.svelte";
  import { getSettings, saveSettings } from "./settings-helpers";
  import SettingGroup from "./rebrand/SettingGroup.svelte";
  import SettingRow from "./rebrand/SettingRow.svelte";

  type Aria2RpcInfo = {
    enabled: boolean;
    port: number;
    secret: string;
    endpoint: string;
  };

  type CliInstallStatus = {
    installed: boolean;
    targetPath: string | null;
    binaryPath: string | null;
    onPath: boolean;
  };

  let settings = $derived(getSettings());
  let rpcInfo = $state<Aria2RpcInfo | null>(null);
  let revealSecret = $state(false);
  let rotatingSecret = $state(false);
  let portInput = $state(16800);

  let cliStatus = $state<CliInstallStatus | null>(null);
  let cliBusy = $state(false);
  const separateCli = $derived(cliStatus && !cliStatus.installed && !cliStatus.binaryPath);

  async function refreshRpc() {
    try {
      const info = await invoke<Aria2RpcInfo>("get_aria2_rpc_info");
      rpcInfo = info;
      portInput = info.port;
    } catch {}
  }

  async function refreshCli() {
    try {
      cliStatus = await invoke<CliInstallStatus>("cli_install_status");
    } catch {}
  }

  async function toggleRpc() {
    const next = !(settings?.bridge?.aria2_rpc_enabled ?? rpcInfo?.enabled ?? false);
    if (await saveSettings({ bridge: { aria2_rpc_enabled: next } })) {
      await refreshRpc();
    }
  }

  async function saveRpcPort() {
    const port = Math.min(65535, Math.max(1024, Math.floor(Number(portInput) || 16800)));
    portInput = port;
    if (await saveSettings({ bridge: { aria2_rpc_port: port } })) {
      await refreshRpc();
    }
  }

  async function rotateSecret() {
    if (rotatingSecret) return;
    rotatingSecret = true;
    try {
      rpcInfo = await invoke<Aria2RpcInfo>("rotate_aria2_rpc_secret");
      revealSecret = false;
      showToast("success", $t("settings.aria2_rpc.rotated") as string);
    } catch {
      showToast("error", $t("common.error") as string);
    } finally {
      rotatingSecret = false;
    }
  }

  async function copyValue(val: string) {
    if (!val) return;
    try {
      await navigator.clipboard.writeText(val);
      showToast("success", $t("downloads.detail.copied") as string);
    } catch {
      showToast("error", $t("common.error") as string);
    }
  }

  async function toggleCliInstall() {
    if (cliBusy || !cliStatus) return;
    cliBusy = true;
    try {
      if (separateCli) {
        await openExternal("https://getomniget.com/docs/cli");
        return;
      }
      cliStatus = await invoke<CliInstallStatus>(
        cliStatus.installed ? "uninstall_cli_from_path" : "install_cli_to_path",
      );
      showToast(
        "success",
        cliStatus.installed
          ? ($t("settings.cli_install.installed_toast") as string)
          : ($t("settings.cli_install.removed_toast") as string),
      );
    } catch (e: unknown) {
      const msg = typeof e === "string" ? e : (e as { message?: string })?.message ?? ($t("common.error") as string);
      showToast("error", msg);
    } finally {
      cliBusy = false;
    }
  }

  function maskSecret(val: string): string {
    if (!val) return "";
    if (val.length <= 8) return "•".repeat(val.length);
    return `${val.slice(0, 4)}…${val.slice(-4)}`;
  }

  onMount(() => {
    void refreshRpc();
    void refreshCli();
  });
</script>

<SettingGroup id="aria2-rpc" icon="network" title={$t("settings.aria2_rpc.title")} description={$t("settings.aria2_rpc.desc")}>
  {@const rpcOn = settings?.bridge?.aria2_rpc_enabled ?? rpcInfo?.enabled ?? false}
  <SettingRow id="setting-aria2-rpc-enabled" label={$t("settings.aria2_rpc.enable")} help={$t("settings.aria2_rpc.enable_desc")} settingKey="settings.aria2_rpc.enable">
    {#snippet control({ id, describedBy })}
      <button {id} type="button" class="toggle" class:on={rpcOn} role="switch" aria-checked={rpcOn} aria-labelledby={`${id}-label`} aria-describedby={describedBy} onclick={toggleRpc}>
        <span class="toggle-knob"></span>
      </button>
    {/snippet}
  </SettingRow>

  <SettingRow id="setting-aria2-rpc-port" label={$t("settings.aria2_rpc.port")} settingKey="settings.aria2_rpc.port">
    {#snippet control({ id, describedBy })}
      <input {id} aria-describedby={describedBy} type="number" class="input-number" dir="ltr" min="1024" max="65535" bind:value={portInput} onchange={saveRpcPort} />
    {/snippet}
  </SettingRow>

  {#if rpcInfo}
    {@const rpc = rpcInfo}
    <SettingRow id="setting-aria2-rpc-endpoint" label={$t("settings.bridge.endpoint_label")} settingKey="settings.aria2_rpc.endpoint">
      {#snippet control({ id })}
        <div class="rpc-row">
          <output {id} class="mono" dir="ltr">{rpc.endpoint}</output>
          <button type="button" class="btn btn-secondary btn-sm" onclick={() => copyValue(rpc.endpoint)}>{$t("settings.bridge.copy")}</button>
        </div>
      {/snippet}
    </SettingRow>
    <SettingRow id="setting-aria2-rpc-secret" label={$t("settings.aria2_rpc.secret")} settingKey="settings.aria2_rpc.secret">
      {#snippet control({ id })}
        <div class="rpc-row">
          <output {id} class="mono" dir="ltr">{revealSecret ? rpc.secret : maskSecret(rpc.secret)}</output>
          <button type="button" class="btn btn-secondary btn-sm" onclick={() => { revealSecret = !revealSecret; }}>
            {revealSecret ? $t("settings.bridge.hide") : $t("settings.bridge.reveal")}
          </button>
          <button type="button" class="btn btn-secondary btn-sm" onclick={() => copyValue(rpc.secret)}>{$t("settings.bridge.copy")}</button>
          <button type="button" class="btn btn-secondary btn-sm" disabled={rotatingSecret} onclick={rotateSecret}>{$t("settings.bridge.rotate")}</button>
        </div>
      {/snippet}
    </SettingRow>
  {/if}
</SettingGroup>

<SettingGroup id="cli-install" icon="blocks" title={$t("settings.cli_install.title")} description={separateCli ? undefined : $t("settings.cli_install.desc")}>
  <SettingRow
    id="setting-cli-install-btn"
    label={separateCli ? $t("settings.cli_install.separate") : cliStatus?.installed ? $t("settings.cli_install.status_installed") : $t("settings.cli_install.status_not_installed")}
    help={separateCli ? undefined : cliStatus?.targetPath ?? $t("settings.cli_install.desc")}
    settingKey="settings.cli_install.title"
  >
    {#snippet control({ id })}
      <button
        {id}
        type="button"
        class="btn btn-sm"
        class:btn-primary={!cliStatus?.installed}
        class:btn-secondary={cliStatus?.installed}
        disabled={cliBusy || !cliStatus}
        onclick={toggleCliInstall}
      >
        {separateCli ? $t("settings.cli_install.guide") : cliStatus?.installed ? $t("settings.cli_install.uninstall") : $t("settings.cli_install.install")}
      </button>
    {/snippet}
  </SettingRow>
</SettingGroup>

<style>
  .rpc-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
    inline-size: 100%;
    min-inline-size: 0;
  }

  .mono {
    font-family: var(--font-mono, ui-monospace, monospace);
    font-size: 12px;
    color: var(--text-muted);
    overflow-wrap: anywhere;
  }
</style>
