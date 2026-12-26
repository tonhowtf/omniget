<script lang="ts">
  import { untrack } from "svelte";
  import { locale, t } from "$lib/i18n";
  import * as api from "$lib/computers/api";
  import { explain, isFault, say } from "$lib/computers/explain";
  import type { Hub } from "$lib/computers/hub.svelte";
  import { shownSize } from "$lib/computers/names";
  import type { Choice, ConflictLine, Mark, Preview, Project, SyncRequest } from "$lib/computers/types";
  import timeAgo from "$lib/time-ago";
  import CIcon, { type CIconName } from "../CIcon.svelte";
  import Sheet from "../Sheet.svelte";

  let { hub, project, isOpen = $bindable(false) }: { hub: Hub; project: Project; isOpen?: boolean } = $props();

  const CHOICES: Choice[] = ["here", "there", "both"];

  let preview = $state.raw<Preview | null>(null);
  let error = $state("");
  let closed = $state(false);
  let choices = $state<Record<string, Choice>>({});
  let all = $state<Choice | null>(null);
  let deletes = $state(false);
  let history = $state<SyncRequest["history"] | null>(null);
  let asked = 0;

  let names = $derived<Record<Choice, string>>({
    here: $t("computers.home.this_one"),
    there: project.computer,
    both: $t("computers.review.both"),
  });
  let git = $derived(preview?.git ?? null);
  let removals = $derived(preview ? preview.totals.removeHere + preview.totals.removeThere : 0);
  let nothing = $derived(
    preview !== null &&
      preview.totals.send + preview.totals.receive + removals + preview.totals.conflicts === 0 &&
      git?.state !== "here" &&
      git?.state !== "there" &&
      git?.state !== "choose",
  );
  let blocked = $derived(
    !preview || nothing || (preview.manyDeletes && !deletes) || (git?.state === "choose" && !history),
  );

  $effect(() => {
    if (isOpen) untrack(() => void compare());
    else asked += 1;
  });

  async function compare() {
    const turn = ++asked;
    preview = null;
    error = "";
    closed = false;
    choices = {};
    all = null;
    deletes = false;
    history = null;
    try {
      const found = await api.compareProject(project.id);
      if (turn === asked) preview = found;
    } catch (e) {
      if (turn !== asked) return;
      error = explain(e);
      closed = isFault(e) && (e.code === "LINK_NOT_ALLOWED" || e.code === "LINK_REFUSED");
    }
  }

  function close() {
    if (!preview && !error) void api.stopProject(project.id).catch(() => {});
    isOpen = false;
  }

  function go() {
    const request: SyncRequest = { choices: $state.snapshot(choices) };
    if (all) request.all = all;
    if (removals > 0) request.deletes = removals;
    if (history) request.history = history;
    isOpen = false;
    void hub.sync(project, request);
  }

  function side(at: [number, number] | null): string {
    return at ? `${shownSize(at[0])} · ${timeAgo(at[1], $locale)}` : $t("computers.review.gone");
  }

  function options(line: ConflictLine): Choice[] {
    return line.why === "deletedHere" || line.why === "deletedThere" ? ["here", "there"] : CHOICES;
  }

  function chosen(line: ConflictLine): Choice | "" {
    const choice = choices[line.path] ?? all ?? "";
    if (choice !== "both" || options(line).includes("both")) return choice;
    return line.here ? "here" : "there";
  }

  const mark = (m: Mark) => [m.branch, m.head?.slice(0, 7)].filter(Boolean).join(" @ ");
</script>

{#snippet list(icon: CIconName, label: string, count: number, lines: { path: string; size?: number }[], bytes?: number)}
  {#if count > 0}
    <details>
      <summary>
        <CIcon name={icon} /><span>{label}</span>
        <strong>{count}</strong>
        {#if bytes}<small>{shownSize(bytes)}</small>{/if}
      </summary>
      <ul>
        {#each lines as line (line.path)}
          <li><code><bdi dir="ltr">{line.path}</bdi></code>{#if line.size !== undefined}<small>{shownSize(line.size)}</small>{/if}</li>
        {/each}
        {#if count > lines.length}<li><small>{$t("computers.review.rest", { count: count - lines.length })}</small></li>{/if}
      </ul>
    </details>
  {/if}
{/snippet}

<Sheet bind:isOpen title={project.name} onclose={close}>
  {#if error}
    <p class="field-error" role="alert">{error}</p>
    <div class="btn-row">
      {#if closed}
        <button class="btn btn-primary btn-sm" onclick={() => void hub.connect({ kind: "known", value: project.pin })}>
          {$t("computers.projects.ask_access")}
        </button>
      {/if}
      <button class="btn btn-secondary btn-sm" onclick={() => void compare()}>{$t("computers.projects.again")}</button>
    </div>
  {:else if !preview}
    <p class="busy" role="status"><span class="spinner" aria-hidden="true"></span>{$t("computers.projects.comparing")}</p>
  {:else if nothing}
    <p class="busy"><CIcon name="check" size={20} />{$t("computers.projects.same")}</p>
  {:else}
    <div class="lists">
      {@render list("right", $t("computers.review.send", { name: project.computer }), preview.totals.send, preview.send, preview.totals.sendBytes)}
      {@render list("left", $t("computers.review.receive"), preview.totals.receive, preview.receive, preview.totals.receiveBytes)}
      {@render list("trash", $t("computers.review.remove_there", { name: project.computer }), preview.totals.removeThere, preview.removeThere.map((path) => ({ path })))}
      {@render list("trash", $t("computers.review.remove_here"), preview.totals.removeHere, preview.removeHere.map((path) => ({ path })))}
      {@render list("warning", $t("computers.review.impossible"), preview.impossible.length, preview.impossible.map((path) => ({ path })))}
    </div>

    {#if git?.state === "there" || git?.state === "here"}
      <p class="git">
        <CIcon name="clock" />
        {$t("computers.review.git", { name: git.state === "there" ? project.computer : names.here, mark: mark(git.to) })}
      </p>
    {:else if git?.state === "skip"}
      <p class="git"><CIcon name="clock" />{say(git.reason)}</p>
    {:else if git?.state === "choose"}
      <fieldset>
        <legend>{$t(git.branches ? "computers.review.git_branches" : "computers.review.git_split")}</legend>
        {#each [["here", names.here, mark(git.here)], ["there", project.computer, mark(git.there)], ["skip", $t("computers.review.git_skip"), ""]] as const as [value, label, at] (value)}
          <label><input type="radio" name="history" {value} bind:group={history} />{label}<code>{at}</code></label>
        {/each}
      </fieldset>
    {/if}

    {#if preview.conflicts.length > 0}
      <fieldset>
        <legend>{$t("computers.review.conflicts", { count: preview.totals.conflicts })}</legend>
        <p class="hint">{$t("computers.review.conflicts_hint")}</p>
        <div class="segmented segmented-fill" role="radiogroup" aria-label={$t("computers.review.for_all")}>
          {#each CHOICES as choice (choice)}
            <button
              class="segmented-btn"
              role="radio"
              class:active={all === choice}
              aria-checked={all === choice}
              onclick={() => ((all = choice), (choices = {}))}>{names[choice]}</button
            >
          {/each}
        </div>
        <ul class="conflicts">
          {#each preview.conflicts as line (line.path)}
            <li>
              <code><bdi dir="ltr">{line.path}</bdi></code>
              <small>{names.here}: {side(line.here)}</small>
              <small>{names.there}: {side(line.there)}</small>
              <select
                class="select"
                aria-label={line.path}
                value={chosen(line)}
                onchange={(e) => (choices[line.path] = e.currentTarget.value as Choice)}
              >
                <option value="" disabled>{$t("computers.review.later")}</option>
                {#each options(line) as choice (choice)}<option value={choice}>{names[choice]}</option>{/each}
              </select>
            </li>
          {/each}
        </ul>
      </fieldset>
    {/if}

    {#if preview.manyDeletes}
      <label class="danger">
        <input type="checkbox" class="checkbox" bind:checked={deletes} />
        <span>{$t("computers.review.many", { count: removals })}</span>
      </label>
    {/if}
    {#each [...preview.notesHere, ...preview.notesThere] as note, i (i)}<p class="hint">{say(note)}</p>{/each}
    <p class="hint">{$t("computers.review.kept")}</p>
  {/if}
  {#snippet actions()}
    <button class="btn btn-secondary" onclick={close}>{nothing ? $t("computers.close") : $t("computers.cancel")}</button>
    {#if !nothing}
      <button class="btn btn-primary" disabled={blocked} onclick={go}><CIcon name="refresh" />{$t("computers.projects.sync")}</button>
    {/if}
  {/snippet}
</Sheet>

<style>
  .lists,
  fieldset {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .lists {
    gap: 0;
    border-radius: var(--radius-md);
    background: var(--fill-1);
  }

  .lists:empty {
    display: none;
  }

  fieldset {
    gap: var(--space-2);
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    padding: 0;
    font-weight: 600;
  }

  .segmented-btn {
    overflow-wrap: anywhere;
  }

  fieldset label,
  .danger {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--text-base);
  }

  fieldset input {
    accent-color: var(--accent);
  }

  .danger {
    align-items: flex-start;
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background: color-mix(in srgb, var(--danger) 10%, transparent);
  }

  .busy,
  .git {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin: 0;
  }

  .busy {
    padding: var(--space-5) 0;
    justify-content: center;
  }

  .hint,
  small {
    margin: 0;
    color: var(--text-dim);
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
    text-wrap: pretty;
  }

  summary {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    cursor: pointer;
    list-style: none;
  }

  summary::-webkit-details-marker {
    display: none;
  }

  summary span {
    flex: 1;
  }

  summary strong {
    font-variant-numeric: tabular-nums;
  }

  ul {
    max-height: 180px;
    margin: 0;
    padding: 0 var(--space-3) var(--space-2);
    overflow-y: auto;
    list-style: none;
  }

  li {
    display: flex;
    justify-content: space-between;
    gap: var(--space-2);
    padding: 2px 0;
  }

  code {
    min-width: 0;
    font-size: var(--text-sm);
    overflow-wrap: anywhere;
  }

  .conflicts {
    max-height: 260px;
    padding: 0;
  }

  .conflicts li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 0 var(--space-3);
    align-items: center;
    padding: var(--space-2) 0;
    border-top: var(--hairline) solid var(--separator);
  }

  .conflicts small {
    grid-column: 1;
  }

  .conflicts .select {
    grid-row: 1 / span 3;
    grid-column: 2;
    max-width: 180px;
  }
</style>
