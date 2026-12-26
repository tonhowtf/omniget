import { describe, expect, it } from "vitest";
import { Keyboard, typed, type Press } from "./keyboard";
import type { ToHost } from "./types";

function press(code: string, key = code, more: Partial<Press> = {}): Press {
  return {
    code,
    key,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    repeat: false,
    isComposing: false,
    altGraph: false,
    ...more,
  };
}

const down = (code: string): ToHost => ({ t: "key", code, down: true });
const up = (code: string): ToHost => ({ t: "key", code, down: false });

describe("typing", () => {
  it("lets the page compose what is printed and sends the rest as keys", () => {
    const k = new Keyboard({ viewer: "windows", host: "windows", mode: "text", swap: true });
    expect(k.down(press("KeyA", "a"))).toEqual({ send: [], take: false });
    expect(k.down(press("Quote", "Dead"))).toEqual({ send: [], take: false });
    expect(k.down(press("Enter"))).toEqual({ send: [down("Enter")], take: true });
    expect(k.up(press("Enter"))).toEqual({ send: [up("Enter")], take: true });
    expect(k.down(press("Space", " "))).toEqual({ send: [down("Space")], take: true });
  });

  it("holds shift back until a key needs it, and lets go before typing", () => {
    const k = new Keyboard({ viewer: "windows", host: "windows", mode: "text", swap: true });
    const shift = { shiftKey: true };
    expect(k.down(press("ShiftLeft", "Shift", shift)).send).toEqual([]);
    expect(k.down(press("KeyA", "A", shift))).toEqual({ send: [], take: false });
    expect(k.down(press("ArrowRight", "ArrowRight", shift)).send).toEqual([down("ShiftLeft"), down("ArrowRight")]);
    expect(k.down(press("KeyB", "B", shift)).send).toEqual([up("ShiftLeft")]);
    expect(k.pointer()).toEqual([down("ShiftLeft")]);
    expect(k.up(press("ShiftLeft", "Shift")).send).toEqual([up("ShiftLeft")]);
  });

  it("leaves a composition alone", () => {
    const k = new Keyboard({ viewer: "macos", host: "windows", mode: "text", swap: true });
    expect(k.down(press("Backspace", "Backspace", { isComposing: true }))).toEqual({ send: [], take: false });
  });

  it("treats AltGr as part of the character", () => {
    const k = new Keyboard({ viewer: "windows", host: "windows", mode: "text", swap: true });
    expect(k.down(press("ControlLeft", "Control", { ctrlKey: true })).send).toEqual([down("ControlLeft")]);
    const graph = { ctrlKey: true, altKey: true, altGraph: true };
    expect(k.down(press("AltRight", "AltGraph", graph)).send).toEqual([up("ControlLeft")]);
    expect(k.down(press("KeyQ", "/", graph))).toEqual({ send: [], take: false });
    expect(k.up(press("AltRight", "AltGraph")).send).toEqual([]);
    expect(k.up(press("ControlLeft", "Control")).send).toEqual([]);
  });
});

describe("a Mac controlling Windows", () => {
  const meta = { metaKey: true };

  it("turns ⌘C into Ctrl+C and never waits for the key to come up", () => {
    const k = new Keyboard({ viewer: "macos", host: "windows", mode: "text", swap: true });
    expect(k.down(press("MetaLeft", "Meta", meta)).send).toEqual([down("ControlLeft")]);
    expect(k.down(press("KeyC", "c", meta))).toEqual({ send: [down("KeyC"), up("KeyC")], take: true });
    expect(k.up(press("MetaLeft", "Meta")).send).toEqual([up("ControlLeft")]);
  });

  it("keeps ⌘ as the Windows key when the swap is off", () => {
    const k = new Keyboard({ viewer: "macos", host: "windows", mode: "text", swap: false });
    expect(k.down(press("MetaLeft", "Meta", meta)).send).toEqual([down("MetaLeft")]);
  });

  it("uses the left option as Alt and the right one to compose", () => {
    const k = new Keyboard({ viewer: "macos", host: "windows", mode: "text", swap: true });
    const alt = { altKey: true };
    k.down(press("AltLeft", "Alt", alt));
    expect(k.down(press("KeyF", "ƒ", alt))).toEqual({ send: [down("AltLeft"), down("KeyF")], take: true });
    expect(k.up(press("AltLeft", "Alt")).send).toEqual([up("AltLeft")]);
    k.down(press("AltRight", "Alt", alt));
    expect(k.down(press("KeyC", "ç", alt))).toEqual({ send: [], take: false });
  });

  it("keeps Ctrl down while either ⌘ or Ctrl is still held", () => {
    const k = new Keyboard({ viewer: "macos", host: "windows", mode: "text", swap: true });
    k.down(press("ControlLeft", "Control", { ctrlKey: true }));
    expect(k.down(press("MetaLeft", "Meta", { ctrlKey: true, metaKey: true })).send).toEqual([]);
    expect(k.up(press("MetaLeft", "Meta", { ctrlKey: true })).send).toEqual([]);
    expect(k.up(press("ControlLeft", "Control")).send).toEqual([up("ControlLeft")]);
  });
});

describe("Windows controlling a Mac", () => {
  it("turns Ctrl into ⌘ and the Windows key into Control", () => {
    const k = new Keyboard({ viewer: "windows", host: "macos", mode: "text", swap: true });
    expect(k.down(press("ControlLeft", "Control", { ctrlKey: true })).send).toEqual([down("MetaLeft")]);
    expect(k.down(press("KeyV", "v", { ctrlKey: true })).send).toEqual([down("KeyV")]);
    expect(k.up(press("KeyV", "v", { ctrlKey: true })).send).toEqual([up("KeyV")]);
    expect(k.up(press("ControlLeft", "Control")).send).toEqual([up("MetaLeft")]);
    expect(k.down(press("MetaLeft", "Meta", { metaKey: true })).send).toEqual([down("ControlLeft")]);
  });
});

describe("same keys", () => {
  it("sends every key by its place, held keys included", () => {
    const k = new Keyboard({ viewer: "windows", host: "windows", mode: "keys", swap: true });
    expect(k.down(press("KeyW", "w"))).toEqual({ send: [down("KeyW")], take: true });
    expect(k.down(press("KeyW", "w", { repeat: true })).send).toEqual([down("KeyW")]);
    expect(k.up(press("KeyW", "w")).send).toEqual([up("KeyW")]);
    expect(k.down(press("ShiftLeft", "Shift", { shiftKey: true })).send).toEqual([down("ShiftLeft")]);
    expect(k.down(press("CapsLock", "CapsLock", { shiftKey: true })).send).toEqual([down("CapsLock"), up("CapsLock")]);
  });
});

describe("what gets lost on the way", () => {
  it("lets go of a modifier whose release never arrived", () => {
    const k = new Keyboard({ viewer: "windows", host: "windows", mode: "keys", swap: true });
    k.down(press("ControlLeft", "Control", { ctrlKey: true }));
    expect(k.down(press("KeyA", "a")).send).toEqual([up("ControlLeft"), down("KeyA")]);
  });

  it("releases everything when the window loses focus", () => {
    const k = new Keyboard({ viewer: "windows", host: "windows", mode: "keys", swap: true });
    k.down(press("KeyW", "w"));
    expect(k.blur()).toEqual([{ t: "release" }]);
    expect(k.up(press("KeyW", "w")).send).toEqual([]);
  });

  it("ignores keys without a name", () => {
    const k = new Keyboard({ viewer: "windows", host: "windows", mode: "text", swap: true });
    expect(k.down(press("", "Process"))).toEqual({ send: [], take: false });
  });
});

describe("text that arrives through the hidden field", () => {
  it("sends only what is new", () => {
    expect(typed("ab", "abc")).toEqual([{ t: "text", text: "c" }]);
    expect(typed("", "é")).toEqual([{ t: "text", text: "é" }]);
    expect(typed("ab", "ab")).toEqual([]);
  });

  it("deletes what an accent popup or a correction replaced", () => {
    expect(typed("ola a", "ola á")).toEqual([down("Backspace"), up("Backspace"), { t: "text", text: "á" }]);
    expect(typed("x👍", "x👎")).toEqual([down("Backspace"), up("Backspace"), { t: "text", text: "👎" }]);
  });
});
