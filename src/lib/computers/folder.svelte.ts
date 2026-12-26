import * as api from "./api";
import { explain, isFault } from "./explain";
import type { FileEntry, Listing, Place, Places } from "./types";

export type SortBy = "name" | "size" | "modifiedMs";

const CLOSED = ["LINK_NOT_ALLOWED", "LINK_REFUSED"];

export class Folder {
  path = $state("");
  parent = $state<string | null>(null);
  places = $state.raw<Place[]>([]);
  entries = $state.raw<FileEntry[]>([]);
  truncated = $state(false);
  busy = $state(false);
  closed = $state(false);
  why = $state("");
  hidden = $state(false);
  sort = $state.raw<{ by: SortBy; down: boolean }>({ by: "name", down: false });
  chosen = $state.raw<ReadonlySet<string>>(new Set());
  #separator = "/";
  #turn = 0;
  #from = "";

  constructor(readonly pin: string | null) {}

  get shown(): FileEntry[] {
    return arrange(this.entries, this.hidden, this.sort);
  }

  async start(path?: string) {
    this.why = "";
    this.closed = false;
    this.busy = true;
    try {
      const { places, separator } = await api.manage<Places>(this.pin, { ask: "places" });
      this.places = places;
      this.#separator = separator;
    } catch (e) {
      this.#failed(e);
      return;
    }
    await this.open(path ?? this.places.find((p) => p.id === "home")?.path ?? "~");
  }

  async open(path: string): Promise<boolean> {
    const turn = ++this.#turn;
    this.busy = true;
    try {
      const listing = await api.manage<Listing>(this.pin, { ask: "list", path });
      if (turn !== this.#turn) return false;
      if (listing.path !== this.path) this.chosen = new Set();
      this.path = listing.path;
      this.parent = listing.parent;
      this.entries = listing.entries;
      this.truncated = listing.truncated;
      this.why = "";
      this.closed = false;
      this.busy = false;
      const names = new Set(listing.entries.map((e) => e.name));
      this.chosen = new Set([...this.chosen].filter((name) => names.has(name)));
      return true;
    } catch (e) {
      if (turn === this.#turn) this.#failed(e);
      return false;
    }
  }

  refresh() {
    return this.path ? this.open(this.path) : this.start();
  }

  join(name: string): string {
    return this.path.endsWith(this.#separator) ? this.path + name : this.path + this.#separator + name;
  }

  get picked(): string[] {
    return this.entries.filter((e) => this.chosen.has(e.name)).map((e) => this.join(e.name));
  }

  pick(name: string, how: { add?: boolean; range?: boolean } = {}) {
    if (how.range && this.#from) {
      const names = this.shown.map((e) => e.name);
      const [a, b] = [names.indexOf(this.#from), names.indexOf(name)].sort((x, y) => x - y);
      if (a >= 0) {
        this.chosen = new Set([...(how.add ? this.chosen : []), ...names.slice(a, b + 1)]);
        return;
      }
    }
    this.#from = name;
    if (!how.add) {
      this.chosen = new Set([name]);
      return;
    }
    const next = new Set(this.chosen);
    if (!next.delete(name)) next.add(name);
    this.chosen = next;
  }

  all() {
    this.chosen = new Set(this.shown.map((e) => e.name));
  }

  by(by: SortBy) {
    this.sort = { by, down: this.sort.by === by ? !this.sort.down : by !== "name" };
  }

  #failed(e: unknown) {
    this.busy = false;
    this.closed = isFault(e) && CLOSED.includes(e.code);
    this.why = explain(e);
  }
}

const byName = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

export function arrange(entries: FileEntry[], hidden: boolean, sort: { by: SortBy; down: boolean }): FileEntry[] {
  const turn = sort.down ? -1 : 1;
  return entries
    .filter((e) => hidden || !e.hidden)
    .sort((a, b) => {
      if (a.dir !== b.dir) return a.dir ? -1 : 1;
      const names = byName.compare(a.name, b.name);
      if (sort.by === "name") return turn * names;
      return turn * ((a[sort.by] ?? 0) - (b[sort.by] ?? 0)) || names;
    });
}

export function slice(count: number, top: number, height: number, row: number, extra = 8) {
  const from = Math.max(0, Math.floor(top / row) - extra);
  return { from, to: Math.min(count, Math.ceil((top + height) / row) + extra) };
}
