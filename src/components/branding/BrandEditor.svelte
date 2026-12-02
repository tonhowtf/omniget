<script lang="ts">
  import { t } from "$lib/i18n";
  import { COLOR_ROLES, FONT_ROLES, imageSrc, readImage, splitList, type Brand } from "$lib/branding/api";
  import { branding, TABS, type Tab } from "$lib/branding/workspace.svelte";
  import BrandPreview from "./BrandPreview.svelte";

  let { brand }: { brand: Brand } = $props();

  let tabEls: HTMLButtonElement[] = $state([]);
  let imageError = $state<string | null>(null);
  let confirmDelete = $state(false);
  let pickers: Record<string, HTMLInputElement | null> = $state({});

  const HEX = /^#[0-9a-fA-F]{6}$/;
  const touch = () => branding.touch();

  const VOICE_TEXT = ["tagline", "pitch", "bio", "tomDeVoz", "manifesto"] as const;
  const VOICE_LISTS = ["pilares", "palavrasUsar", "palavrasEvitar"] as const;
  const STRATEGY_TEXT = ["proposito", "visao", "posicionamento", "territorio", "inimigoComum", "icp", "propostaValor"] as const;
  const STRATEGY_LISTS = ["valores", "concorrentes"] as const;
  const LONG = new Set(["pitch", "bio", "tomDeVoz", "manifesto", "posicionamento", "propostaValor", "icp"]);

  function setHex(role: (typeof COLOR_ROLES)[number], value: string) {
    const v = value.trim().startsWith("#") ? value.trim() : `#${value.trim()}`;
    if (!HEX.test(v)) return;
    brand.visual.cores[role] = v.toLowerCase();
    touch();
  }

  async function pickImage(e: Event, field: "logo" | "avatar") {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    if (!file) return;
    try {
      brand.visual[field] = await readImage(file);
      imageError = null;
      touch();
    } catch (err) {
      imageError = (err as Error).message === "too_big" ? $t("branding.image_too_big") : String(err);
    }
  }

  function clearImage(field: "logo" | "avatar") {
    brand.visual[field] = "";
    touch();
  }

  function setList(group: "verbal" | "estrategia", key: string, text: string) {
    (brand[group] as Record<string, unknown>)[key] = splitList(text);
    touch();
  }

  function tabKey(e: KeyboardEvent, index: number) {
    const moves: Record<string, number> = { ArrowRight: 1, ArrowLeft: -1 };
    if (!(e.key in moves)) return;
    e.preventDefault();
    const next = (index + moves[e.key] + TABS.length) % TABS.length;
    branding.tab = TABS[next] as Tab;
    tabEls[next]?.focus();
  }

  async function remove() {
    if (!confirmDelete) {
      confirmDelete = true;
      setTimeout(() => (confirmDelete = false), 4000);
      return;
    }
    confirmDelete = false;
    await branding.remove(brand.id);
  }
</script>

<div class="be">
  <div class="be-main">
    <div class="be-names">
      <label class="field">
        <span class="field-label">{$t("branding.name")}</span>
        <input class="input input-lg" type="text" maxlength="80" bind:value={brand.nome} oninput={touch} />
      </label>
      <label class="field">
        <span class="field-label">{$t("branding.subtitle_field")}</span>
        <input class="input" type="text" maxlength="160" bind:value={brand.subtitulo} oninput={touch} />
      </label>
    </div>

    <div class="segmented be-tabs" role="tablist" aria-label={$t("branding.tabs_label")}>
      {#each TABS as tab, i (tab)}
        <button
          bind:this={tabEls[i]}
          type="button"
          class="segmented-btn"
          role="tab"
          aria-selected={branding.tab === tab}
          aria-controls="be-panel"
          tabindex={branding.tab === tab ? 0 : -1}
          onclick={() => (branding.tab = tab)}
          onkeydown={(e) => tabKey(e, i)}>{$t(`branding.tab.${tab}`)}</button
        >
      {/each}
    </div>

    <div class="be-panel" id="be-panel" role="tabpanel">
      {#if branding.tab === "visual"}
        <section class="be-group">
          <h3>{$t("branding.colors")}</h3>
          <div class="be-colors">
            {#each COLOR_ROLES as role (role)}
              <div class="be-color">
                <button
                  type="button"
                  class="be-chip"
                  style:background={brand.visual.cores[role]}
                  aria-label={$t(`branding.color.${role}`)}
                  onclick={() => pickers[role]?.click()}
                ></button>
                <input
                  bind:this={pickers[role]}
                  class="be-native"
                  type="color"
                  tabindex="-1"
                  aria-hidden="true"
                  value={brand.visual.cores[role]}
                  oninput={(e) => setHex(role, e.currentTarget.value)}
                />
                <label class="be-color-copy">
                  <span>{$t(`branding.color.${role}`)}</span>
                  <input class="input be-hex" type="text" maxlength="7" value={brand.visual.cores[role]} onchange={(e) => setHex(role, e.currentTarget.value)} />
                </label>
              </div>
            {/each}
          </div>
        </section>

        <section class="be-group">
          <h3>{$t("branding.fonts")}</h3>
          <div class="be-grid">
            {#each FONT_ROLES as role (role)}
              <label class="field">
                <span class="field-label">{$t(`branding.font.${role}`)}</span>
                <input class="input" type="text" style:font-family={`"${brand.visual.fontes[role]}", var(--font-sans)`} bind:value={brand.visual.fontes[role]} oninput={touch} />
              </label>
            {/each}
          </div>
        </section>

        <section class="be-group">
          <h3>{$t("branding.identity")}</h3>
          <div class="be-grid">
            <label class="field">
              <span class="field-label">{$t("branding.handle")}</span>
              <input class="input" type="text" maxlength="40" bind:value={brand.visual.arroba} oninput={touch} />
              <span class="field-hint">{$t("branding.handle_hint")}</span>
            </label>
            <label class="field">
              <span class="field-label">{$t("branding.rights")}</span>
              <input class="input" type="text" maxlength="80" bind:value={brand.visual.direitos} oninput={touch} />
            </label>
          </div>
          <div class="be-grid">
            {#each ["logo", "avatar"] as const as field (field)}
              <div class="field">
                <span class="field-label">{$t(`branding.${field}`)}</span>
                <div class="be-image">
                  {#if imageSrc(brand.visual[field])}
                    <img src={imageSrc(brand.visual[field])} alt="" />
                  {:else}
                    <span class="be-image-empty" aria-hidden="true"></span>
                  {/if}
                  <input bind:this={pickers[field]} class="be-native" type="file" accept="image/png,image/jpeg,image/webp,image/svg+xml" tabindex="-1" aria-hidden="true" onchange={(e) => pickImage(e, field)} />
                  <button type="button" class="btn btn-secondary btn-sm" onclick={() => pickers[field]?.click()}>{$t("branding.choose_image")}</button>
                  {#if brand.visual[field]}<button type="button" class="btn btn-ghost btn-sm" onclick={() => clearImage(field)}>{$t("branding.remove_image")}</button>{/if}
                </div>
                {#if brand.visual[field]?.startsWith("midia:")}<span class="field-hint">{$t("branding.image_local")}</span>{/if}
              </div>
            {/each}
          </div>
          {#if imageError}<p class="field-error" role="alert">{imageError}</p>{/if}
          <label class="field">
            <span class="field-label">{$t("branding.art_direction")}</span>
            <textarea class="input" rows="3" bind:value={brand.visual.direcaoArte} oninput={touch}></textarea>
          </label>
        </section>
      {:else if branding.tab === "voice"}
        <section class="be-group">
          {#each VOICE_TEXT as key (key)}
            <label class="field">
              <span class="field-label">{$t(`branding.voice.${key}`)}</span>
              {#if LONG.has(key)}
                <textarea class="input" rows="3" bind:value={brand.verbal[key]} oninput={touch}></textarea>
              {:else}
                <input class="input" type="text" bind:value={brand.verbal[key]} oninput={touch} />
              {/if}
            </label>
          {/each}
          {#each VOICE_LISTS as key (key)}
            <label class="field">
              <span class="field-label">{$t(`branding.voice.${key}`)}</span>
              <textarea class="input" rows="2" value={brand.verbal[key].join("\n")} onchange={(e) => setList("verbal", key, e.currentTarget.value)}></textarea>
              <span class="field-hint">{$t("branding.list_hint")}</span>
            </label>
          {/each}
        </section>
      {:else}
        <section class="be-group">
          {#each STRATEGY_TEXT as key (key)}
            <label class="field">
              <span class="field-label">{$t(`branding.strategy.${key}`)}</span>
              {#if LONG.has(key)}
                <textarea class="input" rows="3" bind:value={brand.estrategia[key]} oninput={touch}></textarea>
              {:else}
                <input class="input" type="text" bind:value={brand.estrategia[key]} oninput={touch} />
              {/if}
            </label>
          {/each}
          {#each STRATEGY_LISTS as key (key)}
            <label class="field">
              <span class="field-label">{$t(`branding.strategy.${key}`)}</span>
              <textarea class="input" rows="2" value={brand.estrategia[key].join("\n")} onchange={(e) => setList("estrategia", key, e.currentTarget.value)}></textarea>
              <span class="field-hint">{$t("branding.list_hint")}</span>
            </label>
          {/each}
        </section>
      {/if}
    </div>
  </div>

  <aside class="be-side">
    <BrandPreview {brand} />
    {#if brand.chaveMcp}
      <p class="be-key">{$t("branding.mcp_key")} <code>{brand.chaveMcp}</code></p>
    {/if}
    <div class="be-side-actions">
      {#if !brand.padrao}
        <button type="button" class="btn btn-secondary btn-sm" onclick={() => branding.makeDefault(brand.id)}>{$t("branding.make_default")}</button>
      {/if}
      <button type="button" class="btn btn-ghost btn-sm be-danger" onclick={remove}>{confirmDelete ? $t("branding.delete_confirm") : $t("branding.delete")}</button>
    </div>
  </aside>
</div>

<style>
  .be {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 260px;
    gap: var(--space-5);
    align-items: start;
  }

  .be-main {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    min-width: 0;
  }

  .be-names {
    display: grid;
    gap: var(--space-3);
  }

  .be-tabs {
    align-self: flex-start;
  }

  .be-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin-bottom: var(--space-5);
  }

  .be-group h3 {
    margin: 0;
    font-size: var(--text-sm);
    font-weight: 650;
    color: var(--text-dim);
  }

  .be-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: var(--space-3);
  }

  .be-colors {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: var(--space-3);
  }

  .be-color {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .be-chip {
    width: 40px;
    height: 40px;
    flex-shrink: 0;
    border: 0;
    border-radius: var(--radius-md);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
    cursor: pointer;
  }

  .be-chip:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .be-native {
    position: absolute;
    width: 1px;
    height: 1px;
    opacity: 0;
    pointer-events: none;
  }

  .be-color-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    font-size: var(--text-caption);
    color: var(--text-dim);
  }

  .be-hex {
    width: 100%;
    font-family: var(--font-mono);
    text-transform: lowercase;
  }

  .be-image {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .be-image img,
  .be-image-empty {
    width: 44px;
    height: 44px;
    border-radius: var(--radius-md);
    object-fit: contain;
    background: var(--surface);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
  }

  .be-side {
    position: sticky;
    top: var(--space-4);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .be-key {
    margin: 0;
    font-size: var(--text-caption);
    color: var(--text-dim);
    overflow-wrap: anywhere;
  }

  .be-side-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .be-danger {
    color: var(--error);
  }

  @media (max-width: 820px) {
    .be {
      grid-template-columns: minmax(0, 1fr);
    }

    .be-side {
      position: static;
      max-width: 320px;
    }
  }
</style>
