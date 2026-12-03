<script lang="ts">
  import { t } from "$lib/i18n";
  import { COLOR_ROLES, imageSrc, type Brand } from "$lib/branding/api";

  let { brand }: { brand: Brand } = $props();

  let c = $derived(brand.visual.cores);
  let f = $derived(brand.visual.fontes);
  let logo = $derived(imageSrc(brand.visual.logo) ?? imageSrc(brand.visual.avatar));
  let headline = $derived(brand.verbal.tagline || brand.nome);
  let words = $derived(headline.split(" "));
  let body = $derived(brand.verbal.pitch || brand.subtitulo || brand.verbal.bio);
  let initials = $derived(brand.nome.trim().slice(0, 2).toUpperCase());
</script>

<figure class="bp" aria-label={$t("branding.preview_label")}>
  <div class="bp-slide" style:background={c.fundo} style:color={c.texto}>
    <div class="bp-top">
      {#if logo}
        <img class="bp-logo" src={logo} alt="" />
      {:else}
        <span class="bp-mark" style:background={c.destaque} style:color={c.fundo}>{initials}</span>
      {/if}
      {#if brand.visual.arroba}<span class="bp-handle" style:font-family={`"${f.detalhe}", ui-monospace, monospace`}>{brand.visual.arroba}</span>{/if}
    </div>
    <p class="bp-title" style:font-family={`"${f.titulo}", var(--font-display)`}>
      {#each words as w, i (i)}<span style:color={i === words.length - 1 ? c.destaque : undefined}>{w}</span>{" "}{/each}
    </p>
    {#if body}<p class="bp-body" style:font-family={`"${f.corpo}", var(--font-sans)`}>{body}</p>{/if}
    <div class="bp-foot">
      <span class="bp-cta" style:background={c.destaque} style:color={c.fundo} style:font-family={`"${f.corpo}", var(--font-sans)`}>{brand.nome}</span>
      <span class="bp-rights" style:color={c.neutra}>{brand.visual.direitos}</span>
    </div>
  </div>
  <div class="bp-swatches" aria-hidden="true">
    {#each COLOR_ROLES as role (role)}<span style:background={c[role]}></span>{/each}
  </div>
</figure>

<style>
  .bp {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin: 0;
  }

  .bp-slide {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    aspect-ratio: 4 / 5;
    padding: 9% 8%;
    border-radius: var(--radius-lg);
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
    overflow: hidden;
  }

  .bp-top {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .bp-logo {
    max-width: 40%;
    max-height: 36px;
    object-fit: contain;
  }

  .bp-mark {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    font-size: 12px;
    font-weight: 700;
  }

  .bp-handle {
    font-size: 11px;
    opacity: 0.8;
  }

  .bp-title {
    margin: auto 0 0;
    font-size: clamp(20px, 2.6vw, 30px);
    font-weight: 800;
    line-height: 1.05;
    letter-spacing: -0.01em;
    overflow-wrap: anywhere;
  }

  .bp-body {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    opacity: 0.85;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .bp-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .bp-cta {
    padding: 6px 12px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 650;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 60%;
  }

  .bp-rights {
    font-size: 10px;
  }

  .bp-swatches {
    display: flex;
    height: 14px;
    border-radius: var(--radius-sm);
    overflow: hidden;
    box-shadow: inset 0 0 0 var(--hairline) var(--content-border);
  }

  .bp-swatches span {
    flex: 1;
  }
</style>
