<script lang="ts">
  import { t } from "$lib/i18n";
  import { audioLanguages, pickedAudioLanguage } from "$lib/audio-languages";

  type FormatInfo = {
    format_id: string;
    ext: string;
    resolution: string | null;
    width: number | null;
    height: number | null;
    fps: number | null;
    vcodec: string | null;
    acodec: string | null;
    filesize: number | null;
    filesize_is_estimate?: boolean;
    tbr: number | null;
    has_video: boolean;
    has_audio: boolean;
    format_note: string | null;
    language?: string | null;
  };

  let {
    platform,
    isPlaylist = false,
    formats = $bindable([]),
    downloadMode,
    selectedQuality,
    customFormatsOpen = $bindable(false),
    mergeAudio = false,
    selectedFormatId = $bindable<string | null>(null),
    selectedAudioLanguage = $bindable<string | null>(null),
    loadingFormats = false,
    formatError = null as string | null,
    onLoadFormats,
    onSelectFormat,
    onClearFormat,
    onPresetBest,
    onPresetMusic,
  } = $props();

  function formatFilesize(bytes: number | null, isEstimate = false): string {
    if (bytes === null) return "—";
    const prefix = isEstimate ? "~" : "";
    if (bytes < 1024) return `${prefix}${bytes} B`;
    if (bytes < 1024 * 1024) return `${prefix}${(bytes / 1024).toFixed(0)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${prefix}${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    return `${prefix}${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }

  const languageNames =
    typeof Intl !== "undefined" && "DisplayNames" in Intl
      ? new Intl.DisplayNames(undefined, { type: "language" })
      : null;

  function formatAudioLanguage(code: string | null | undefined): string | null {
    if (!code) return null;
    try {
      return languageNames?.of(code) ?? code;
    } catch {
      return code;
    }
  }

  function formatCodec(codec: string | null): string {
    if (!codec || codec === "none") return "—";
    return codec.split(".")[0];
  }

  type Preset = "best" | "music" | "custom" | null;
  let activePreset = $derived<Preset>(
    customFormatsOpen ? "custom" :
    downloadMode === "audio" ? "music" :
    downloadMode === "auto" && selectedQuality === "best" ? "best" : null
  );
  let expanded = $state(true);
  let panelOpen = $derived(expanded && formats.length > 0);

  let bestVA = $derived([...formats].reverse().find(f => f.has_video && f.has_audio) ?? null);
  let bestAudio = $derived([...formats].reverse().find(f => f.has_audio && !f.has_video) ?? null);
  let bestVideo = $derived([...formats].reverse().find(f => f.has_video && !f.has_audio) ?? null);

  let hasMusicPreset = $derived(bestAudio !== null);

  let languages = $derived(audioLanguages(formats));
  let originalLanguage = $derived(languages.find(l => l.original)?.code ?? "");

  let selectedFormatLabel = $derived.by(() => {
    if (!selectedFormatId) return null;
    const f = formats.find(fmt => fmt.format_id === selectedFormatId);
    if (!f) return selectedFormatId;
    if (mergeAudio && !bestAudio && bestVA) {
      return `${f.format_id} · V → V+A · ${$t("omnibox.mode_auto")}`;
    }
    const parts: string[] = [];
    if (f.resolution) parts.push(f.resolution);
    parts.push(f.ext);
    if (f.has_video && f.has_audio) parts.push("V+A");
    else if (f.has_video) parts.push("V");
    else if (f.has_audio) parts.push("A");
    return parts.join(" · ");
  });

  function isYtdlpPlatform(p: string): boolean {
    return !["telegram", "unknown"].includes(p);
  }

  function toggleCustom() {
    customFormatsOpen = !customFormatsOpen;
    if (selectedFormatId) onClearFormat();
  }

  function toggleFormats() {
    if (formats.length) {
      expanded = !expanded;
    } else {
      expanded = true;
      onLoadFormats();
    }
  }

</script>

{#if isYtdlpPlatform(platform) && isPlaylist}
  <div class="formats-playlist-note">
    {$t('omnibox.formats_playlist_note')}
  </div>
{:else if isYtdlpPlatform(platform)}
  <button
    class="button formats-toggle-btn"
    onclick={toggleFormats}
    aria-expanded={panelOpen}
    disabled={loadingFormats}
  >
    {#if loadingFormats}
      <span class="feedback-spinner small-spinner"></span>
    {:else}
      <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
        <path d="M4 6h16M4 12h16M4 18h16" />
      </svg>
    {/if}
    {#if loadingFormats}
      {$t('omnibox.view_formats')}...
    {:else if panelOpen}
      {$t('omnibox.hide_formats')}
    {:else}
      {$t('omnibox.view_formats')}
      {#if selectedFormatLabel || selectedAudioLanguage}
        <span>· {selectedFormatLabel ?? formatAudioLanguage(selectedAudioLanguage)}</span>
      {/if}
    {/if}
  </button>

  {#if formatError && formats.length === 0}
    <div class="formats-error">
      <span class="formats-error-text">{formatError}</span>
      <button class="button formats-retry-btn" onclick={onLoadFormats}>
        {$t('omnibox.retry')}
      </button>
    </div>
  {/if}

  {#if panelOpen}
    <div class="formats-panel">
      <div class="formats-presets" role="radiogroup" aria-label={$t('omnibox.formats_presets_label')}>
        {#if bestVA || bestVideo}
          <button
            type="button"
            class="preset-pill"
            class:active={activePreset === "best"}
            onclick={onPresetBest}
            role="radio"
            aria-checked={activePreset === "best"}
          >
            <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <polygon points="5 3 19 12 5 21 5 3" />
            </svg>
            <span>{$t('omnibox.preset_best')}</span>
          </button>
        {/if}
        {#if hasMusicPreset}
          <button
            type="button"
            class="preset-pill"
            class:active={activePreset === "music"}
            onclick={onPresetMusic}
            role="radio"
            aria-checked={activePreset === "music"}
          >
            <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M9 18V5l12-2v13" />
              <circle cx="6" cy="18" r="3" />
              <circle cx="18" cy="16" r="3" />
            </svg>
            <span>{$t('omnibox.preset_music')}</span>
          </button>
        {/if}
        <button
          type="button"
          class="preset-pill"
          class:active={activePreset === "custom"}
          onclick={toggleCustom}
          role="radio"
          aria-checked={activePreset === "custom"}
        >
          <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="12" cy="12" r="3" />
            <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
          </svg>
          <span>{$t('omnibox.preset_custom')}</span>
        </button>
      </div>

      {#if languages.length > 1}
        <label class="audio-language">
          <span class="audio-language-label">{$t('omnibox.audio_language')}</span>
          <select
            class="audio-language-select"
            value={selectedAudioLanguage ?? originalLanguage}
            disabled={!!selectedFormatId && !mergeAudio}
            onchange={(e) => { selectedAudioLanguage = pickedAudioLanguage(languages, e.currentTarget.value); }}
          >
            {#if !originalLanguage}
              <option value="">—</option>
            {/if}
            {#each languages as language (language.code)}
              <option value={language.code}>{formatAudioLanguage(language.code)}</option>
            {/each}
          </select>
        </label>
      {/if}

      {#if selectedFormatId}
        <div class="format-selected">
          <span class="format-selected-label">{selectedFormatLabel}</span>
          <button class="format-clear-btn" onclick={onClearFormat} aria-label={$t('common.close')}>
            <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <path d="M18 6L6 18M6 6l12 12" />
            </svg>
          </button>
        </div>
      {:else}
        <div class="formats-info">
          <span class="formats-note">
            {$t('omnibox.formats_merge_note')}
          </span>
        </div>
      {/if}

      {#if activePreset === "custom"}
        <div class="formats-list">
          <div class="format-header">
            <span>ID</span>
            <span>{$t('omnibox.fmt_type')}</span>
            <span>{$t('omnibox.fmt_quality')}</span>
            <span>{$t('omnibox.fmt_streams')}</span>
            <span>{$t('omnibox.fmt_video')}</span>
            <span>{$t('omnibox.fmt_audio')}</span>
            <span>{$t('omnibox.fmt_size')}</span>
            <span>{$t('omnibox.fmt_speed')}</span>
          </div>
          {#each formats as fmt (fmt.format_id)}
            <button
              class="format-row"
              class:format-row-selected={selectedFormatId === fmt.format_id}
              aria-pressed={selectedFormatId === fmt.format_id}
              onclick={() => onSelectFormat(fmt.format_id)}
            >
              <span class="format-id">{fmt.format_id}</span>
              <span class="format-ext">{fmt.ext}</span>
              <span class="format-res">{fmt.resolution ?? "—"}</span>
              <span class="format-codec">
                {#if fmt.has_video && fmt.has_audio}
                  V+A
                {:else if fmt.has_video}
                  V
                {:else if fmt.has_audio}
                  A
                {:else}
                  —
                {/if}
              </span>
              <span class="format-vcodec">{formatCodec(fmt.vcodec)}</span>
              <span class="format-acodec">
                {formatCodec(fmt.acodec)}{#if formatAudioLanguage(fmt.language)}<span class="format-lang"> · {formatAudioLanguage(fmt.language)}</span>{/if}
              </span>
              <span class="format-size">{formatFilesize(fmt.filesize, fmt.filesize_is_estimate)}</span>
              {#if fmt.tbr}
                <span class="format-tbr">{fmt.tbr.toFixed(0)}k</span>
              {:else}
                <span class="format-tbr">—</span>
              {/if}
            </button>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
{/if}

<style>
  .formats-toggle-btn {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    white-space: normal;
    max-inline-size: 100%;
    gap: 6px;
    font-size: var(--text-base);
  }

  .formats-playlist-note {
    padding: calc(var(--padding) / 2) var(--padding);
    background: var(--button-elevated);
    border-radius: calc(var(--border-radius) - 2px);
    border-left: 3px solid var(--cta);
    font-size: var(--text-sm);
    color: var(--secondary);
    line-height: 1.4;
  }

  .small-spinner {
    width: 12px;
    height: 12px;
    border-width: 1.5px;
  }

  .formats-error {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--padding);
    padding: calc(var(--padding) / 2) var(--padding);
    background: var(--button-elevated);
    border-radius: calc(var(--border-radius) - 2px);
    border-left: 3px solid var(--danger);
  }

  .formats-error-text {
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--secondary);
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .formats-retry-btn {
    font-size: var(--text-sm);
    padding: 4px 10px;
    flex-shrink: 0;
  }

  .formats-panel {
    display: flex;
    flex-direction: column;
    gap: calc(var(--padding) / 2);
    width: 100%;
    background: var(--button);
    border-radius: var(--border-radius);
    box-shadow: var(--button-box-shadow);
    padding: var(--padding);
    max-height: 400px;
    overflow: hidden;
  }

  .formats-presets {
    display: flex;
    gap: calc(var(--padding) / 2);
    flex-wrap: wrap;
  }

  .preset-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 14px;
    font-size: 13px;
    font-weight: 500;
    color: var(--secondary);
    background: var(--button);
    border: none;
    border-radius: 999px;
    cursor: pointer;
    transition: background 0.15s, border-color 0.15s, color 0.15s;
  }

  @media (hover: hover) {
    .preset-pill:hover {
      background: var(--button-hover);
      border-color: var(--content-border);
    }
  }

  .preset-pill:active {
    background: var(--button-press);
  }

  .preset-pill.active {
    background: var(--button-elevated);
    border-color: var(--accent, var(--secondary));
    color: var(--primary, var(--secondary));
  }

  .preset-pill:focus-visible {
    outline: 2px solid var(--accent, var(--secondary));
    outline-offset: 2px;
  }

  .audio-language {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--padding);
    min-width: 0;
  }

  .audio-language-label {
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--secondary);
    flex-shrink: 0;
  }

  .audio-language-select {
    min-width: 0;
    max-width: 60%;
    padding: 6px 10px;
    font-size: var(--text-sm);
    font-family: inherit;
    color: var(--secondary);
    background: var(--button-elevated);
    border: none;
    border-radius: calc(var(--border-radius) - 2px);
    cursor: pointer;
  }

  .audio-language-select:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .audio-language-select:focus-visible {
    outline: 2px solid var(--accent, var(--secondary));
    outline-offset: 2px;
  }

  .formats-info {
    display: flex;
    justify-content: center;
    align-items: center;
  }

  .formats-note {
    font-size: 11px;
    color: var(--gray);
    text-align: center;
    line-height: 1.4;
  }

  .formats-list {
    max-height: 240px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    background: var(--button);
    border-radius: var(--border-radius);
    box-shadow: var(--button-box-shadow);
    scrollbar-width: none;
  }

  .formats-list::-webkit-scrollbar {
    display: none;
  }

  .format-header {
    display: grid;
    grid-template-columns: 48px 48px 80px 32px 64px 64px 64px 48px;
    gap: 2px;
    padding: calc(var(--padding) / 2) calc(var(--padding) / 2 + 4px);
    font-size: 10px;
    font-weight: 600;
    color: var(--gray);
    opacity: 0.7;
    text-transform: uppercase;
    letter-spacing: 0.5px;
    border-bottom: none;
    position: sticky;
    top: 0;
    background: var(--button);
  }

  .format-row {
    display: grid;
    grid-template-columns: 48px 48px 80px 32px 64px 64px 64px 48px;
    align-items: center;
    gap: 2px;
    padding: calc(var(--padding) / 2) calc(var(--padding) / 2 + 4px);
    font-size: 11px;
    font-weight: 500;
    color: var(--gray);
    background: transparent;
    border: none;
    cursor: pointer;
    text-align: left;
    border-bottom: none;
  }

  .format-row:last-child {
    border-bottom: none;
  }

  @media (hover: hover) {
    .format-row:hover {
      background: var(--button-hover);
      color: var(--secondary);
    }
  }

  .format-row:active {
    background: var(--button-press);
  }

  .format-row-selected {
    background: var(--button-elevated);
    color: var(--secondary);
  }

  .format-lang {
    color: var(--tertiary);
  }

  .format-id {
    color: var(--secondary);
    font-weight: 500;
  }

  .format-ext {
    color: var(--accent);
  }

  .format-res {
    color: var(--secondary);
  }

  .format-codec {
    text-align: center;
  }

  .format-selected {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--padding);
    padding: var(--padding);
    background: var(--button-elevated);
    border-radius: calc(var(--border-radius) - 2px);
    font-size: 13px;
  }

  .format-selected-label {
    color: var(--secondary);
    font-weight: 500;
    flex: 1;
  }

  .format-clear-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    background: transparent;
    border: none;
    cursor: pointer;
    color: var(--secondary);
    padding: 0;
  }

  @media (max-width: 535px) {
    .format-header,
    .format-row {
      grid-template-columns: 40px 40px 64px 24px 56px 56px 56px 40px;
      font-size: 10px;
    }

    .format-header {
      font-size: 9px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
  }
</style>
