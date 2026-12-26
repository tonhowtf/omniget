import * as api from "./api";
import { explain } from "./explain";
import type { Working } from "./types";

export type Entry =
  | { kind: "mine" | "said" | "error"; text: string }
  | {
      kind: "step";
      id: string;
      tool: string;
      input: Record<string, unknown>;
      state: "running" | "done" | "failed" | "stopped";
      output: string;
    }
  | { kind: "ask"; id: string; tool: string; preview: string; open: boolean };

export interface StepText {
  key: string;
  values: Record<string, string | number>;
  detail: string;
}

const MAX_ENTRIES = 400;

const text = (value: unknown) => (typeof value === "string" ? value : "");

function acts(steps: unknown): string {
  if (!Array.isArray(steps)) return "";
  return steps
    .map((step: Record<string, unknown>) => {
      const keys = [...(Array.isArray(step.modifiers) ? step.modifiers : []), text(step.key)].filter(Boolean).join("+");
      return [text(step.action).replace("_", " "), text(step.text) ? JSON.stringify(step.text) : keys].filter(Boolean).join(" ");
    })
    .join(" · ");
}

export function describe(tool: string, input: Record<string, unknown>, name: string): StepText {
  const said = (key: string, detail = "", values: StepText["values"] = {}): StepText => ({
    key: `computers.ai.${key}`,
    values: { name, ...values },
    detail,
  });
  switch (tool) {
    case "computer_look":
      if (input.what === "windows") return said("saw_windows");
      return input.what === "elements" ? said("saw_elements", text(input.app)) : said("saw_picture");
    case "computer_act":
      return said("acted", acts(input.steps));
    case "computer_run":
      return said("ran", text(input.command));
    case "computer_files":
      return said(input.op === "write" ? "wrote" : input.op === "read" ? "read" : "listed", text(input.path));
    case "computer_copy": {
      const paths = Array.isArray(input.paths) ? input.paths.map(text).join("\n") : "";
      return said(input.to === "there" ? "copied_there" : "copied_here", paths);
    }
    case "computer_sync":
      return text(input.project) ? said("synced", text(input.project)) : said("saw_projects");
    default:
      return said("used", "", { tool });
  }
}

export function wanted(tool: string, preview: string, name: string): StepText | null {
  if (!tool.startsWith("computer_")) return null;
  let input: Record<string, unknown>;
  try {
    input = JSON.parse(preview) ?? {};
  } catch {
    return null;
  }
  const asks = (key: string, detail: string[], values: StepText["values"] = {}): StepText => ({
    key: `computers.ai.want_${key}`,
    values: { name, ...values },
    detail: detail.filter(Boolean).join("\n"),
  });
  switch (tool) {
    case "computer_run":
      return asks("run", [text(input.command), text(input.cwd)]);
    case "computer_act":
      return asks("act", [acts(input.steps)]);
    case "computer_files":
      return asks(input.op === "write" ? "write" : input.op === "read" ? "read" : "list", [
        text(input.path),
        text(input.content),
      ]);
    case "computer_copy": {
      const paths = Array.isArray(input.paths) ? input.paths.map(String) : [];
      const folder = text(input.folder);
      return asks(input.to === "there" ? "copy_there" : "copy_here", [...paths, folder && `→ ${folder}`], {
        count: paths.length,
      });
    }
    case "computer_sync":
      return asks(input.project ? "sync" : "projects", [text(input.project)]);
    default:
      return null;
  }
}

export class HelperTalk {
  entries = $state.raw<Entry[]>([]);
  busy = $state(false);
  #cut = false;

  constructor(
    readonly pin: string,
    readonly name: string,
  ) {}

  async ask(helper: string, request: string, careful: boolean) {
    const line = request.trim();
    if (!line || this.busy) return;
    this.busy = true;
    this.#cut = false;
    this.#add({ kind: "mine", text: line });
    try {
      await api.askHelper(this.pin, helper, line, careful, (event) => this.heard(event));
    } catch (e) {
      this.#cut = true;
      this.#add({ kind: "error", text: explain(e) });
    } finally {
      this.busy = false;
      this.#settle();
    }
  }

  heard(event: Working) {
    switch (event.t) {
      case "text": {
        const last = this.entries.at(-1);
        if (last?.kind === "said") {
          this.entries = [...this.entries.slice(0, -1), { ...last, text: last.text + event.text }];
        } else if (event.text.trim()) {
          this.#add({ kind: "said", text: event.text });
        }
        break;
      }
      case "step":
        this.#add({ kind: "step", id: event.id, tool: event.tool, input: event.input ?? {}, state: "running", output: "" });
        break;
      case "done":
        this.entries = this.entries.map((entry) =>
          entry.kind === "step" && entry.id === event.id
            ? { ...entry, state: event.ok ? "done" : "failed", output: event.output }
            : entry,
        );
        break;
      case "ask":
        this.#add({ kind: "ask", id: event.id, tool: event.tool, preview: event.preview, open: true });
        break;
      case "answered":
        this.#answered(event.id);
        break;
    }
  }

  async answer(id: string, allow: boolean) {
    this.#answered(id);
    try {
      await api.answerHelper(this.pin, id, allow);
    } catch (e) {
      this.#add({ kind: "error", text: explain(e) });
    }
  }

  stop() {
    this.#cut = true;
    void api.stopHelper(this.pin).catch(() => {});
  }

  clear() {
    this.entries = [];
    void api.forgetHelper(this.pin).catch(() => {});
  }

  #answered(id: string) {
    this.entries = this.entries.map((entry) =>
      entry.kind === "ask" && entry.id === id ? { ...entry, open: false } : entry,
    );
  }

  #settle() {
    this.entries = this.entries.map((entry) => {
      if (entry.kind === "ask") return { ...entry, open: false };
      if (entry.kind !== "step" || entry.state !== "running") return entry;
      return { ...entry, state: this.#cut ? "stopped" : "done" };
    });
  }

  #add(entry: Entry) {
    this.entries = [...this.entries, entry].slice(-MAX_ENTRIES);
  }
}
