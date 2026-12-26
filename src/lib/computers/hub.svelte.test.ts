import { beforeEach, describe, expect, it, vi } from "vitest";
import type { LinkState, Project } from "./types";

vi.stubGlobal("$state", Object.assign(<T>(value: T) => value, { raw: <T>(value: T) => value }));

const toasts: string[] = [];
vi.mock("$lib/stores/toast-store.svelte", () => ({
  showToast: (type: string, message: string) => toasts.push(`${type} ${message}`),
}));
vi.mock("$lib/i18n", async () => {
  const { readable } = await import("svelte/store");
  return { t: readable((key: string, vars?: object) => (vars ? `${key} ${JSON.stringify(vars)}` : key)) };
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => ({}) }));

const pending: ((state: LinkState) => void)[] = [];
let projects: Project[] = [];
let listed = 0;
let sync: () => Promise<unknown> = async () => ({});
let full: () => Promise<unknown> = async () => ({});
vi.mock("./api", () => ({
  look: async () => named("first"),
  state: () => new Promise((done) => pending.push(done)),
  projects: async () => {
    listed += 1;
    return projects;
  },
  syncProject: () => sync(),
  fullControl: () => full(),
}));

const { folderName, Hub, suggestedFolder } = await import("./hub.svelte");

const named = (name: string) => ({ me: { name } }) as unknown as LinkState;
const project = { id: "p", pin: "pin", name: "Site" } as Project;
const nothing = { sent: 0, received: 0, removed: 0, failed: [], waiting: null, history: null, historyNote: null };

describe("the page of computers", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    toasts.length = 0;
    pending.length = 0;
    listed = 0;
  });

  it("never lets an old answer replace a newer one", async () => {
    const hub = new Hub();
    const old = hub.refresh();
    const fresh = hub.refresh();
    pending[1](named("new"));
    await fresh;
    pending[0](named("old"));
    await old;
    expect(hub.state?.me.name).toBe("new");
  });

  it("joins many events into one request", async () => {
    const hub = new Hub();
    for (let i = 0; i < 20; i++) hub.happened({ event: "project", id: "p" });
    await vi.advanceTimersByTimeAsync(300);
    expect(listed).toBe(1);
    hub.happened({ event: "project", id: "p" });
    hub.close();
    await vi.advanceTimersByTimeAsync(300);
    expect(listed).toBe(1);
  });

  it("offers to ask for access when the other computer is closed to this one", async () => {
    const hub = new Hub();
    sync = async () => {
      throw { code: "LINK_NOT_ALLOWED", key: "not_allowed", message: "" };
    };
    expect(await hub.sync(project)).toBeNull();
    expect(hub.closed).toEqual({ pin: true });
    expect(toasts).toEqual([]);
    sync = async () => ({ ...nothing, sent: 2, received: 1 });
    await hub.sync(project);
    expect(hub.closed).toEqual({});
    expect(toasts).toEqual(['success computers.projects.done {"count":3}']);
  });

  it("stays quiet when the person has something to choose", async () => {
    const hub = new Hub();
    sync = async () => ({ ...nothing, waiting: { for: "conflicts", count: 2 } });
    expect((await hub.sync(project))?.waiting).toEqual({ for: "conflicts", count: 2 });
    expect(toasts).toEqual([]);
  });

  it("tells how turning on full control ended", async () => {
    const hub = new Hub();
    full = async () => ({ ...named("on"), behindFirewall: false });
    expect(await hub.fullControl(["pin"], "pt")).toBe(true);
    expect(hub.state?.me.name).toBe("on");
    full = async () => ({ ...named("on"), behindFirewall: true });
    await hub.fullControl(["pin"], "pt");
    full = async () => ({ ...named("off"), behindFirewall: false });
    await hub.fullControl(null, "pt");
    full = async () => {
      throw { code: "LINK_NOT_ALLOWED", key: "not_changed", message: "" };
    };
    expect(await hub.fullControl(["pin"], "pt")).toBe(false);
    expect(toasts).toEqual([
      "success computers.full.done",
      "warning computers.full.firewall",
      "success computers.full.gone",
      "error computers.says.not_changed",
    ]);
  });

  it("suggests a folder that exists on any system", () => {
    expect(folderName("C:\\Users\\me\\site\\")).toBe("site");
    expect(folderName("/Users/me/my site")).toBe("my site");
    expect(suggestedFolder('a:b"c')).toBe("~/Projects/a-b-c");
  });
});
