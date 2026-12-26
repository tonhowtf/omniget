import type { Os } from "$lib/platform";
import type { ToHost } from "./types";

export type KeyMode = "text" | "keys";

export interface Press {
  code: string;
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  repeat: boolean;
  isComposing: boolean;
  altGraph: boolean;
}

export interface Setup {
  viewer: Os;
  host: string;
  mode: KeyMode;
  swap: boolean;
}

export interface Answer {
  send: ToHost[];
  take: boolean;
}

const MODIFIERS = new Set([
  "ControlLeft",
  "ControlRight",
  "ShiftLeft",
  "ShiftRight",
  "AltLeft",
  "AltRight",
  "MetaLeft",
  "MetaRight",
]);

const nothing: Answer = { send: [], take: false };

export function pressOf(e: KeyboardEvent): Press {
  return {
    code: e.code,
    key: e.key,
    ctrlKey: e.ctrlKey,
    metaKey: e.metaKey,
    altKey: e.altKey,
    shiftKey: e.shiftKey,
    repeat: e.repeat,
    isComposing: e.isComposing || e.keyCode === 229,
    altGraph: e.key === "AltGraph" || e.getModifierState("AltGraph"),
  };
}

export function typed(before: string, after: string): ToHost[] {
  const old = [...before];
  const now = [...after];
  let same = 0;
  while (same < old.length && same < now.length && old[same] === now[same]) same += 1;
  const send: ToHost[] = [];
  for (let gone = old.length - same; gone > 0; gone -= 1) {
    send.push({ t: "key", code: "Backspace", down: true }, { t: "key", code: "Backspace", down: false });
  }
  const text = now.slice(same).join("");
  if (text) send.push({ t: "text", text });
  return send;
}

export class Keyboard {
  readonly #setup: Setup;
  readonly #held = new Set<string>();
  readonly #sent = new Set<string>();
  readonly #pressed = new Set<string>();

  constructor(setup: Setup) {
    this.#setup = setup;
  }

  down(e: Press): Answer {
    if (e.isComposing || !e.code) return nothing;
    const send = this.#missed(e);
    if (MODIFIERS.has(e.code)) return this.#modifier(e, send);
    if (e.code === "CapsLock") {
      if (this.#setup.mode === "text") return { send, take: false };
      return { send: [...send, ...tap("CapsLock")], take: true };
    }
    if (this.#prints(e)) {
      this.#letGo(["ShiftLeft", "ShiftRight", "AltLeft", "AltRight"], send);
      return { send, take: false };
    }
    this.#press([...this.#held], send);
    if (this.#setup.viewer === "macos" && e.metaKey) {
      send.push(...tap(e.code));
    } else {
      this.#pressed.add(e.code);
      send.push({ t: "key", code: e.code, down: true });
    }
    return { send, take: true };
  }

  up(e: Press): Answer {
    if (!e.code) return nothing;
    if (MODIFIERS.has(e.code)) {
      this.#held.delete(e.code);
      const send: ToHost[] = [];
      this.#drop(send);
      return { send, take: false };
    }
    if (e.code === "CapsLock" && this.#setup.mode === "keys" && this.#setup.viewer === "macos") {
      return { send: tap("CapsLock"), take: true };
    }
    if (!this.#pressed.delete(e.code)) return nothing;
    return { send: [{ t: "key", code: e.code, down: false }], take: true };
  }

  pointer(): ToHost[] {
    const send: ToHost[] = [];
    this.#press([...this.#held], send);
    return send;
  }

  blur(): ToHost[] {
    this.#held.clear();
    this.#sent.clear();
    this.#pressed.clear();
    return [{ t: "release" }];
  }

  #prints(e: Press): boolean {
    if (this.#setup.mode === "keys" || e.code === "Space") return false;
    if (e.key !== "Dead" && [...e.key].length !== 1) return false;
    if (e.altGraph) return true;
    return !e.ctrlKey && !e.metaKey && !this.#held.has("AltLeft") && !(e.altKey && this.#setup.viewer !== "macos");
  }

  #composes(code: string, e: Press): boolean {
    if (this.#setup.mode === "keys" || code !== "AltRight") return false;
    return this.#setup.viewer === "macos" || e.altGraph;
  }

  #modifier(e: Press, send: ToHost[]): Answer {
    if (this.#composes(e.code, e)) {
      if (e.altGraph) {
        this.#held.delete("ControlLeft");
        this.#drop(send);
      }
      return { send, take: false };
    }
    this.#held.add(e.code);
    const waits = this.#setup.mode === "text" && /^(Shift|Alt)/.test(e.code);
    if (!waits) this.#press([e.code], send);
    return { send, take: !e.code.startsWith("Shift") };
  }

  #missed(e: Press): ToHost[] {
    const flags: [string, boolean][] = [
      ["Control", e.ctrlKey],
      ["Shift", e.shiftKey],
      ["Alt", e.altKey],
      ["Meta", e.metaKey],
    ];
    for (const [name, on] of flags) {
      if (on || e.code.startsWith(name)) continue;
      this.#held.delete(`${name}Left`);
      this.#held.delete(`${name}Right`);
    }
    const send: ToHost[] = [];
    this.#drop(send);
    return send;
  }

  #mapped(code: string): string {
    const { viewer, host, swap } = this.#setup;
    if (!swap || (viewer === "macos") === (host === "macos")) return code;
    if (code.startsWith("Meta")) return code.replace("Meta", "Control");
    if (code.startsWith("Control") && host === "macos") return code.replace("Control", "Meta");
    return code;
  }

  #press(codes: string[], send: ToHost[]) {
    for (const code of codes) {
      const mapped = this.#mapped(code);
      if (this.#sent.has(mapped)) continue;
      this.#sent.add(mapped);
      send.push({ t: "key", code: mapped, down: true });
    }
  }

  #drop(send: ToHost[]) {
    const wanted = new Set([...this.#held].map((code) => this.#mapped(code)));
    this.#letGo(
      [...this.#sent].filter((code) => !wanted.has(code)),
      send,
    );
  }

  #letGo(codes: string[], send: ToHost[]) {
    for (const code of codes) {
      if (this.#sent.delete(code)) send.push({ t: "key", code, down: false });
    }
  }
}

function tap(code: string): ToHost[] {
  return [
    { t: "key", code, down: true },
    { t: "key", code, down: false },
  ];
}
