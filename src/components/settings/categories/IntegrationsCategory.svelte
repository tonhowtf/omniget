<script lang="ts">
  import SettingsPhoneApp from "#components/settings/SettingsPhoneApp.svelte";
  import SettingsBrowserExtension from "#components/settings/SettingsBrowserExtension.svelte";
  import SettingsIntegrationsTools from "#components/settings/SettingsIntegrationsTools.svelte";
  import SettingsSuperpowers from "#components/settings/integrations/SettingsSuperpowers.svelte";
  import SettingsWorld from "#components/settings/SettingsWorld.svelte";
  import RichPresencePanel from "#components/settings/RichPresencePanel.svelte";
</script>

<SettingsBrowserExtension />
<SettingsPhoneApp />
<SettingsIntegrationsTools />
<SettingsSuperpowers />
<SettingsWorld />
<RichPresencePanel />
