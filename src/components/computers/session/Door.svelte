<script lang="ts">
  import { t } from "$lib/i18n";
  import type { Remote } from "$lib/computers/session.svelte";
  import CIcon from "../CIcon.svelte";

  let { remote }: { remote: Remote } = $props();

  let text = $state("");
  let reads = $derived(remote.phase === "password" || remote.phase === "code");
  let parts = $derived([remote.number.slice(0, 3), remote.number.slice(3)]);
  let ready = $derived(remote.phase === "code" ? /^\d{6}$/.test(text.replace(/\s/g, "")) : text.length > 0);

  function send(e: SubmitEvent) {
    e.preventDefault();
    if (!ready) return;
    const answer = remote.phase === "code" ? text.replace(/\s/g, "") : text;
    text = "";
    void remote.answer(answer);
  }

  function start(field: HTMLInputElement) {
    field.focus();
  }
</script>

<div class="door">
  <section class="card" aria-live="polite" aria-labelledby="door-title">
    {#if remote.phase === "ended"}
      <span class="mark"><CIcon name="monitor" size={26} /></span>
      <h1 id="door-title">{$t("computers.session.over")}</h1>
      <p>{remote.why}</p>
      <div class="actions">
        <button class="btn btn-secondary" onclick={() => remote.quit()}>{$t("computers.close")}</button>
        <button class="btn btn-primary" onclick={() => remote.retry()}>{$t("computers.session.again")}</button>
      </div>
    {:else if remote.phase === "asking"}
      <h1 id="door-title">{$t("computers.session.allow_there", { name: remote.name })}</h1>
      <p class="number" aria-label={remote.number.split("").join(" ")}>
        <span>{parts[0]}</span><span>{parts[1]}</span>
      </p>
      <p>{$t("computers.session.same_number")}</p>
      <p class="waiting"><span class="spinner" aria-hidden="true"></span>{$t("computers.session.waiting")}</p>
      <div class="actions">
        <button class="btn btn-ghost" onclick={() => remote.quit()}>{$t("computers.cancel")}</button>
        {#if remote.offersPassword}
          <button class="btn btn-secondary" onclick={() => void remote.connect(true)}>
            {$t("computers.session.use_password")}
          </button>
        {/if}
      </div>
    {:else if reads}
      <span class="mark"><CIcon name="lock" size={26} /></span>
      <h1 id="door-title">
        {remote.phase === "code" ? $t("computers.session.type_code") : $t("computers.session.type_password", { name: remote.name })}
      </h1>
      {#if remote.wrong}<p class="field-error" role="alert">{$t("computers.session.wrong_password")}</p>{/if}
      <form onsubmit={send}>
        {#key remote.phase}
          <input
            class="input input-lg"
            type={remote.phase === "code" ? "text" : "password"}
            inputmode={remote.phase === "code" ? "numeric" : undefined}
            autocomplete="off"
            maxlength={remote.phase === "code" ? 7 : 200}
            aria-labelledby="door-title"
            bind:value={text}
            use:start
          />
        {/key}
        <div class="actions">
          <button type="button" class="btn btn-ghost" onclick={() => remote.quit()}>{$t("computers.cancel")}</button>
          <button type="submit" class="btn btn-primary" disabled={!ready}>{$t("computers.connect")}</button>
        </div>
      </form>
    {:else}
      <span class="spinner big" aria-hidden="true"></span>
      <h1 id="door-title">
        {remote.phase === "lost"
          ? $t("computers.session.coming_back", { name: remote.name })
          : $t("computers.session.connecting", { name: remote.name })}
      </h1>
      <div class="actions">
        <button class="btn btn-secondary" onclick={() => remote.quit()}>
          {remote.phase === "lost" ? $t("computers.close") : $t("computers.cancel")}
        </button>
      </div>
    {/if}
  </section>
</div>

<style>
  .door {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding: var(--space-5);
    overflow: auto;
  }

  .card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3);
    width: min(420px, 100%);
    padding: var(--space-6) var(--space-5);
    border-radius: var(--radius-xl);
    background: var(--popup-bg);
    box-shadow: var(--elev-3);
    color: var(--text);
    text-align: center;
  }

  .mark {
    color: var(--text-dim);
  }

  h1 {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-lg);
    font-weight: 600;
    letter-spacing: var(--track-snug);
    text-wrap: balance;
    overflow-wrap: anywhere;
  }

  p {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--text-base);
    line-height: var(--leading-base);
    text-wrap: pretty;
  }

  p.field-error {
    color: var(--danger);
  }

  .number {
    display: flex;
    gap: 0.35em;
    padding: var(--space-3) var(--space-5);
    border-radius: var(--radius-lg);
    background: var(--fill-1);
    color: var(--text);
    font-size: 44px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.06em;
    line-height: 1.1;
    direction: ltr;
  }

  .waiting {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--text-sm);
  }

  .big {
    width: 28px;
    height: 28px;
  }

  form {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    width: 100%;
  }

  .input {
    width: 100%;
    text-align: center;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }
</style>
