import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Lanes } from "./api";
import { ALL, VIEW, type HostInfo, type LinkEvent, type Session, type ToHost } from "./types";

vi.stubGlobal("$state", Object.assign(<T>(value: T) => value, { raw: <T>(value: T) => value }));
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
const page = { hidden: false, hasFocus: () => true };
vi.stubGlobal("document", page);

const toasts: string[] = [];
vi.mock("$lib/stores/toast-store.svelte", () => ({
  showToast: (type: string, message: string) => toasts.push(`${type} ${message}`),
}));
vi.mock("$lib/i18n", async () => {
  const { readable } = await import("svelte/store");
  return { t: readable((key: string) => key) };
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => ({}) }));

const told: ToHost[] = [];
const calls: { password: boolean; lanes: Lanes; done: (s: Session) => void; failed: (e: unknown) => void }[] = [];
let files: string | null = null;
let want = ALL;
const left = vi.fn();
vi.mock("./api", () => ({
  seat: async () => ({ to: { kind: "known", value: "pin" }, name: "Notebook", want, connected: false }),
  connect: (password: boolean, lanes: Lanes) =>
    new Promise((done, failed) => calls.push({ password, lanes, done, failed })),
  tell: async (messages: ToHost[]) => {
    told.push(...messages);
  },
  focus: async () => {},
  leave: async () => left(),
  step: async () => {},
  record: async () => "/videos/session.mp4",
  pasteFiles: async () => files,
}));

const { Remote } = await import("./session.svelte");

const info: HostInfo = {
  card: { pin: "pin", name: "Notebook", os: "windows", arch: "x86_64", version: "1.0.5", port: 1 },
  user: "someone",
  osVersion: "11",
  displays: [
    { index: 0, name: "A", bounds: { x: 0, y: 0, w: 1, h: 1 }, width: 1, height: 1, scale: 1, primary: false },
    { index: 1, name: "B", bounds: { x: 0, y: 0, w: 1, h: 1 }, width: 1, height: 1, scale: 1, primary: true },
  ],
  audio: true,
  blockInput: true,
  privacy: true,
  macs: [],
};
const session: Session = { id: "s1", pin: "pin", name: "Notebook", grant: ALL, info, alone: false };
const canvas = { getContext: () => ({ drawImage() {} }), width: 0, height: 0 } as unknown as HTMLCanvasElement;
const settle = () => vi.advanceTimersByTimeAsync(0);

async function live() {
  const remote = new Remote();
  void remote.start(canvas);
  await settle();
  calls[0].done(session);
  await settle();
  return remote;
}

const key = (code: string, more: object = {}) =>
  ({
    code,
    key: code,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    repeat: false,
    isComposing: false,
    keyCode: 0,
    getModifierState: () => false,
    preventDefault() {},
    ...more,
  }) as unknown as KeyboardEvent;

beforeEach(() => {
  vi.useFakeTimers();
  told.length = 0;
  calls.length = 0;
  toasts.length = 0;
  files = null;
  want = ALL;
  page.hidden = false;
  left.mockClear();
});
afterEach(() => vi.useRealTimers());

describe("a session", () => {
  it("shows the number while the owner decides, then the main screen", async () => {
    const remote = new Remote();
    void remote.start(canvas);
    await settle();
    calls[0].lanes.says({ step: "asking", number: "123456", password: true });
    expect([remote.phase, remote.number, remote.offersPassword]).toEqual(["asking", "123456", true]);
    calls[0].done(session);
    await settle();
    expect(remote.phase).toBe("live");
    expect(told[0]).toMatchObject({ t: "video", display: 1, quality: "balanced", paused: false });
    expect(told).toContainEqual({ t: "audio", on: true });
  });

  it("starts again with the password when the person prefers it", async () => {
    const remote = new Remote();
    void remote.start(canvas);
    await settle();
    void remote.connect(true);
    calls[0].failed({ code: "LINK_CLOSED", key: null, message: "" });
    await settle();
    expect(calls[1].password).toBe(true);
    expect(remote.phase).toBe("connecting");
    calls[1].lanes.says({ step: "password", again: true });
    expect([remote.phase, remote.wrong]).toEqual(["password", true]);
  });

  it("comes back by itself after the connection drops, privacy included", async () => {
    const remote = await live();
    remote.privacy(true);
    calls[0].lanes.says({ t: "ended", reason: "x", key: "lost", again: true });
    expect(remote.phase).toBe("lost");
    await vi.advanceTimersByTimeAsync(500);
    calls[1].failed({ code: "LINK_UNREACHABLE", key: null, message: "" });
    await vi.advanceTimersByTimeAsync(1000);
    expect(remote.phase).toBe("lost");
    told.length = 0;
    calls[2].done({ ...session, id: "s2" });
    await settle();
    expect(remote.phase).toBe("live");
    expect(told).toContainEqual({ t: "privacy", on: true });
  });

  it("asks for the chosen resolution again only while it is in place", async () => {
    const small = { width: 800, height: 600 };
    const usual = { width: 1920, height: 1080 };
    const remote = await live();
    const comesBack = async () => {
      calls[calls.length - 1].lanes.says({ t: "ended", reason: "x", key: "lost", again: true });
      await vi.advanceTimersByTimeAsync(500);
      told.length = 0;
      calls[calls.length - 1].done(session);
      await settle();
      return told.filter((message) => message.t === "resize");
    };
    remote.resize(small);
    await settle();
    expect(told).toContainEqual({ t: "resize", display: 1, size: small });
    calls[0].lanes.says({ t: "sizes", display: 1, sizes: [usual, small], now: small, changed: true });
    expect(remote.sizes?.now).toEqual(small);
    expect(await comesBack()).toEqual([{ t: "resize", display: 1, size: small }]);
    calls[calls.length - 1].lanes.says({ t: "sizes", display: 1, sizes: [usual, small], now: usual, changed: false });
    expect(await comesBack()).toEqual([]);
  });

  it("does not insist when the owner ends it", async () => {
    const remote = await live();
    calls[0].lanes.says({ t: "ended", reason: "x", key: "owner_ended", again: false });
    expect([remote.phase, remote.why]).toEqual(["ended", "computers.says.owner_ended"]);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls.length).toBe(1);
  });

  it("connects once more in the same window, the way it was asked now", async () => {
    const remote = await live();
    calls[0].lanes.says({ t: "ended", reason: "x", key: "owner_ended", again: false });
    want = VIEW;
    void remote.again();
    void remote.again();
    await settle();
    expect(calls.length).toBe(2);
    expect([remote.phase, remote.viewOnly]).toEqual(["connecting", true]);
    calls[1].done(session);
    await settle();
    expect(remote.phase).toBe("live");
  });

  it("gives up after three minutes without an answer", async () => {
    const remote = await live();
    calls[0].lanes.says({ t: "ended", reason: "x", key: "lost", again: true });
    for (let i = 0; i < 60 && remote.phase === "lost"; i += 1) {
      await vi.advanceTimersByTimeAsync(8_000);
      calls.at(-1)?.failed({ code: "LINK_UNREACHABLE", key: null, message: "" });
      await settle();
    }
    expect(remote.phase).toBe("ended");
  });

  it("only watches when the person asked to watch", async () => {
    const remote = await live();
    remote.viewOnly = true;
    told.length = 0;
    remote.move(0.5, 0.5);
    remote.button(0.5, 0.5, 0, true);
    remote.keydown(key("Enter"), { value: "" } as HTMLTextAreaElement);
    await settle();
    expect(told).toEqual([]);
  });

  it("puts the pen away when it may no longer draw there", async () => {
    const remote = await live();
    remote.pen = "#ff3b30";
    calls[0].lanes.says({ t: "grant", grant: { ...ALL, files: false } });
    expect(remote.pen).toBe("#ff3b30");
    calls[0].lanes.says({ t: "grant", grant: VIEW });
    expect(remote.pen).toBe(null);
  });

  it("pastes copied files there once they arrive", async () => {
    const remote = await live();
    told.length = 0;
    files = "t1";
    remote.keydown(key("KeyV", { ctrlKey: true, metaKey: true, key: "v" }), { value: "" } as HTMLTextAreaElement);
    await settle();
    expect(told).toEqual([]);
    const view = { id: "t1", pin: "pin", receiving: false, into: null, error: null };
    remote.happened({ event: "transfer", view: { ...view, phase: "done" } } as unknown as LinkEvent);
    await settle();
    expect(told).toEqual([{ t: "combo", name: "paste" }]);
  });

  it("keeps the picture coming while it records behind other windows", async () => {
    const remote = await live();
    page.hidden = true;
    remote.look();
    await remote.record();
    await settle();
    expect(told.at(-1)).toMatchObject({ t: "video", paused: false });
    await remote.record();
    await settle();
    expect(told.at(-1)).toMatchObject({ t: "video", paused: true });
  });

  it("says which protected window full control still cannot reach", async () => {
    const remote = await live();
    const hear = calls[0].lanes.says;
    const state = { t: "state", blockInput: false, privacy: false, audio: true } as const;
    hear({ ...state, protected: true, outOfReach: false });
    expect(remote.missing).toBe("protected");
    hear({ t: "reach", screen: true, input: true, blocked: false, signedIn: true });
    expect(remote.missing).toBeNull();
    hear({ ...state, protected: false, outOfReach: true });
    hear({ t: "reach", screen: false, input: true, blocked: false, signedIn: true });
    expect(remote.missing).toBeNull();
    hear({ t: "reach", screen: false, input: false, blocked: false, signedIn: false });
    expect(remote.missing).toBe("out_of_reach");
  });

  it("sends Ctrl+Alt+Del only where full control is on", async () => {
    const remote = await live();
    told.length = 0;
    remote.combo("ctrlAltDel");
    await settle();
    expect(told).toEqual([]);
    expect(toasts).toEqual(["info computers.says.needs_full_control"]);
    calls[0].lanes.says({ t: "reach", screen: false, input: false, blocked: false, signedIn: true });
    remote.combo("ctrlAltDel");
    await settle();
    expect(told).toEqual([{ t: "combo", name: "ctrlAltDel" }]);
  });

  it("knows the keyboard there is blocked by either side of the session", async () => {
    const remote = await live();
    expect(remote.blocked).toBe(false);
    calls[0].lanes.says({ t: "reach", screen: false, input: false, blocked: true, signedIn: true });
    expect(remote.blocked).toBe(true);
  });

  it("leaves when the other computer starts controlling this one", async () => {
    const remote = await live();
    remote.happened({ event: "hosting", sessions: [{ pin: "pin" }] } as unknown as LinkEvent);
    expect(left).toHaveBeenCalled();
  });
});
