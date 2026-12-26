import { get } from "svelte/store";
import { t } from "$lib/i18n";
import { showToast } from "$lib/stores/toast-store.svelte";
import * as api from "./api";
import { explain, isFault, learn } from "./explain";
import { ALL, type LinkEvent, type LinkState, type Outcome, type Permissions, type Project, type SyncRequest, type To } from "./types";

const CALM = 250;
const REFUSED = ["LINK_NOT_ALLOWED", "LINK_REFUSED"];

const tr = (key: string, vars?: Record<string, string | number>) => get(t)(key, vars) as string;

export class Hub {
  state = $state.raw<LinkState | null>(null);
  projects = $state.raw<Project[] | null>(null);
  why = $state("");
  closed = $state.raw<Record<string, true>>({});
  #turn = 0;
  #listed = 0;
  #later: { state?: ReturnType<typeof setTimeout>; projects?: ReturnType<typeof setTimeout> } = {};

  async open() {
    this.why = "";
    await learn();
    try {
      await this.#take(api.look(true));
      await this.list();
    } catch (e) {
      this.why = explain(e);
    }
  }

  close() {
    this.#turn += 1;
    this.#listed += 1;
    clearTimeout(this.#later.state);
    clearTimeout(this.#later.projects);
    void api.look(false).catch(() => {});
  }

  async refresh() {
    await this.#take(api.state()).catch(() => {});
  }

  async list() {
    const turn = ++this.#listed;
    const projects = await api.projects();
    if (turn === this.#listed) this.projects = projects;
  }

  async change(work: Promise<LinkState>): Promise<boolean> {
    try {
      await this.#take(work);
      return true;
    } catch (e) {
      showToast("error", explain(e));
      return false;
    }
  }

  async act(work: Promise<unknown>, done?: string): Promise<boolean> {
    try {
      await work;
      if (done) showToast("success", done);
      return true;
    } catch (e) {
      showToast("error", explain(e));
      return false;
    }
  }

  async fullControl(pins: string[] | null, language: string): Promise<boolean> {
    const work = api.fullControl(pins, language);
    if (!(await this.change(work))) return false;
    if ((await work).behindFirewall) showToast("warning", tr("computers.full.firewall"));
    else showToast("success", tr(pins ? "computers.full.done" : "computers.full.gone"));
    return true;
  }

  connect(to: To, want: Permissions = ALL): Promise<boolean> {
    return this.act(api.open(to, want));
  }

  async sync(project: Project, request: SyncRequest = {}): Promise<Outcome | null> {
    try {
      const outcome = await api.syncProject(project.id, request);
      this.#open(project.pin);
      this.#told(project, outcome);
      return outcome;
    } catch (e) {
      this.#refused(project, e);
      return null;
    } finally {
      await this.list().catch(() => {});
    }
  }

  happened(event: LinkEvent) {
    if (["nearby", "asking", "askClosed", "hosting", "offered"].includes(event.event)) {
      this.#soon("state", () => this.refresh());
    }
    if (event.event === "project") this.#soon("projects", () => this.list().catch(() => {}));
  }

  #refused(project: Project, e: unknown) {
    if (isFault(e) && REFUSED.includes(e.code)) this.closed = { ...this.closed, [project.pin]: true };
    else showToast("error", explain(e), { title: project.name });
  }

  #open(pin: string) {
    if (!this.closed[pin]) return;
    const { [pin]: _, ...closed } = this.closed;
    this.closed = closed;
  }

  #told(project: Project, outcome: Outcome) {
    if (outcome.waiting) return;
    const changed = outcome.sent + outcome.received + outcome.removed;
    const failed = outcome.failed.length;
    if (failed > 0) showToast("warning", tr("computers.projects.some_failed", { count: failed }), { title: project.name });
    else if (changed > 0) showToast("success", tr("computers.projects.done", { count: changed }), { title: project.name });
    else showToast("success", tr("computers.projects.same"), { title: project.name });
  }

  #soon(what: "state" | "projects", work: () => Promise<void>) {
    if (this.#later[what]) return;
    this.#later[what] = setTimeout(() => {
      this.#later[what] = undefined;
      void work();
    }, CALM);
  }

  async #take(work: Promise<LinkState>) {
    const turn = ++this.#turn;
    const state = await work;
    if (turn === this.#turn) this.state = state;
  }
}

export function folderName(path: string): string {
  return path.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? "";
}

export function suggestedFolder(name: string): string {
  return `~/Projects/${name.replace(/[<>:"/\\|?*]/g, "-").trim()}`;
}
