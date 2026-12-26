import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FileAsk, FileEntry } from "./types";

vi.stubGlobal("$state", Object.assign(<T>(value: T) => value, { raw: <T>(value: T) => value }));
vi.mock("$lib/i18n", async () => {
  const { readable } = await import("svelte/store");
  return { t: readable((key: string) => key) };
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => ({}) }));

let answer: (ask: FileAsk) => Promise<unknown> = async () => ({});
vi.mock("./api", () => ({ manage: (_pin: string | null, ask: FileAsk) => answer(ask) }));

const { arrange, Folder, slice } = await import("./folder.svelte");

const entry = (name: string, more: Partial<FileEntry> = {}): FileEntry => ({
  name,
  dir: false,
  link: false,
  hidden: false,
  size: 0,
  modifiedMs: 0,
  ...more,
});
const listing = (path: string, entries: FileEntry[]) => ({ path, parent: null, entries, truncated: false });

describe("a folder on either computer", () => {
  beforeEach(() => {
    answer = async (ask) =>
      ask.ask === "places"
        ? { places: [{ id: "home", path: "C:\\Users\\me" }], separator: "\\" }
        : listing("C:\\Users\\me", ["a", "b", "c", "d"].map((n) => entry(n)));
  });

  it("starts at home and joins paths the way that system does", async () => {
    const folder = new Folder("pin");
    await folder.start();
    expect(folder.path).toBe("C:\\Users\\me");
    expect(folder.join("b.txt")).toBe("C:\\Users\\me\\b.txt");
  });

  it("shows only the last folder asked for", async () => {
    const folder = new Folder("pin");
    let slow: (value: unknown) => void = () => {};
    answer = (ask) =>
      ask.ask === "list" && ask.path === "/slow"
        ? new Promise((done) => (slow = done))
        : Promise.resolve(listing("/fast", []));
    const first = folder.open("/slow");
    await folder.open("/fast");
    slow(listing("/slow", []));
    await first;
    expect(folder.path).toBe("/fast");
  });

  it("chooses one, several and a range", async () => {
    const folder = new Folder(null);
    await folder.start();
    folder.pick("b");
    folder.pick("d", { range: true });
    expect([...folder.chosen]).toEqual(["b", "c", "d"]);
    folder.pick("c", { add: true });
    expect([...folder.chosen]).toEqual(["b", "d"]);
    expect(folder.picked).toEqual(["C:\\Users\\me\\b", "C:\\Users\\me\\d"]);
    answer = async () => listing("C:\\Users\\me", [entry("d")]);
    await folder.refresh();
    expect([...folder.chosen]).toEqual(["d"]);
  });

  it("says when the other computer is closed to this one", async () => {
    const folder = new Folder("pin");
    answer = async () => {
      throw { code: "LINK_NOT_ALLOWED", key: "not_allowed", message: "" };
    };
    await folder.start();
    expect(folder.closed).toBe(true);
    expect(folder.why).toBe("computers.says.not_allowed");
    expect(folder.busy).toBe(false);
  });

  it("puts folders first and hides what the system hides", () => {
    const entries = [entry("b10"), entry("B2", { size: 5 }), entry(".git", { hidden: true, dir: true }), entry("z", { dir: true })];
    expect(arrange(entries, false, { by: "name", down: false }).map((e) => e.name)).toEqual(["z", "B2", "b10"]);
    expect(arrange(entries, true, { by: "size", down: true }).map((e) => e.name)).toEqual([".git", "z", "B2", "b10"]);
  });

  it("draws only the rows on the screen", () => {
    expect(slice(20_000, 30_000, 600, 30, 5)).toEqual({ from: 995, to: 1025 });
    expect(slice(3, 0, 600, 30)).toEqual({ from: 0, to: 3 });
  });
});
