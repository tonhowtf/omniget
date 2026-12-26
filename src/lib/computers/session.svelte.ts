import { get } from "svelte/store";
import { t } from "$lib/i18n";
import { currentOs } from "$lib/platform";
import { showToast } from "$lib/stores/toast-store.svelte";
import * as api from "./api";
import { explain, isFault, learn, say } from "./explain";
import { InputQueue } from "./input";
import { Keyboard, pressOf, typed, type KeyMode } from "./keyboard";
import { decodesVideo, Player } from "./player";
import { mayReturn, retryIn, WAIT_FOR_NETWORK, WAIT_FOR_RESTART } from "./retry";
import { Speaker } from "./speaker";
import {
  VIEW,
  type About,
  type Combo,
  type Display,
  type HostState,
  type Line,
  type LinkEvent,
  type Permissions,
  type Places,
  type PowerAction,
  type Quality,
  type Reach,
  type Session,
  type Size,
  type Sizes,
  type ToHost,
  type Told,
  type Transfer,
} from "./types";

export type Phase = "connecting" | "asking" | "password" | "code" | "live" | "lost" | "ended";
export type Panel = "chat" | "ai";

export interface Prefs {
  quality: Quality;
  mode: KeyMode;
  swap: boolean;
  clipboard: boolean;
  sound: boolean;
  fit: boolean;
}

const PREFS = "omniget.computers.session";
const DEFAULTS: Prefs = { quality: "balanced", mode: "text", swap: true, clipboard: true, sound: true, fit: true };
const AT_REST: HostState = { protected: false, outOfReach: false, blockInput: false, privacy: false, audio: false };
const NO_REACH: Reach = { screen: false, input: false, blocked: false, signedIn: false };
const PASTE_WAIT = 4_000;
const MAX_LINES = 200;

const tr = (key: string, vars?: Record<string, string | number>) => get(t)(key, vars) as string;

export function readPrefs(): Prefs {
  try {
    return { ...DEFAULTS, ...(JSON.parse(localStorage.getItem(PREFS) ?? "{}") as Partial<Prefs>) };
  } catch {
    return { ...DEFAULTS };
  }
}

export class Remote {
  phase = $state<Phase>("connecting");
  name = $state("");
  number = $state("");
  offersPassword = $state(false);
  wrong = $state(false);
  why = $state("");
  session = $state.raw<Session | null>(null);
  grant = $state.raw<Permissions>(VIEW);
  displays = $state.raw<Display[]>([]);
  display = $state(0);
  frame = $state.raw<Size>({ width: 0, height: 0 });
  room = $state.raw<Size>({ width: 0, height: 0 });
  sizes = $state.raw<Sizes | null>(null);
  about = $state.raw<About | null>(null);
  latency = $state<number | null>(null);
  host = $state.raw<HostState>(AT_REST);
  reach = $state.raw<Reach>(NO_REACH);
  cursor = $state.raw<{ x: number; y: number; shape: string } | null>(null);
  theirs = $state(false);
  viewOnly = $state(false);
  pen = $state<string | null>(null);
  recording = $state(false);
  lines = $state.raw<Line[]>([]);
  unread = $state(0);
  copied = $state.raw<{ names: string[]; bytes: number } | null>(null);
  moving = $state.raw<Transfer | null>(null);
  panel = $state<Panel | null>(null);
  prefs = $state.raw<Prefs>(readPrefs());

  #canvas: HTMLCanvasElement | null = null;
  #context: CanvasRenderingContext2D | null = null;
  #turn = 0;
  #queue: InputQueue | null = null;
  #keyboard: Keyboard | null = null;
  #player: Player | null = null;
  #speaker = new Speaker();
  #video = decodesVideo();
  #tries = 0;
  #lostAt = 0;
  #limit = WAIT_FOR_NETWORK;
  #retry: ReturnType<typeof setTimeout> | undefined;
  #mine = { x: 0, y: 0, at: 0 };
  #typed = "";
  #pasting: { id: string; since: number } | null = null;
  #wanted = { privacy: false, blockInput: false, sizes: new Map<number, Size>() };

  get controls(): boolean {
    return this.phase === "live" && this.grant.input && !this.viewOnly;
  }

  get alone(): boolean {
    return this.phase === "live" && (this.session?.alone ?? false);
  }

  get blocked(): boolean {
    return this.host.blockInput || this.reach.blocked;
  }

  get missing(): "protected" | "out_of_reach" | null {
    if (this.phase !== "live" || this.reach.screen) return null;
    if (this.host.protected) return "protected";
    return this.controls && this.host.outOfReach && !this.reach.input ? "out_of_reach" : null;
  }

  get os(): string {
    return this.session?.info.card.os ?? "windows";
  }

  async start(canvas: HTMLCanvasElement) {
    this.#canvas = canvas;
    this.#context = canvas.getContext("2d", { alpha: false, desynchronized: true });
    await learn();
    await this.again();
  }

  async again() {
    const turn = ++this.#turn;
    try {
      const seat = await api.seat();
      if (turn !== this.#turn) return;
      this.name = seat.name;
      this.viewOnly = !seat.want.input;
    } catch (e) {
      if (turn === this.#turn) this.#end(explain(e));
      return;
    }
    this.retry();
  }

  async connect(password: boolean) {
    const turn = ++this.#turn;
    const mine = () => turn === this.#turn;
    clearTimeout(this.#retry);
    this.#player?.close();
    this.#queue?.close();
    if (this.phase !== "lost") this.phase = "connecting";
    this.wrong = false;
    this.why = "";
    const player = new Player({
      draw: (image, width, height, top) => mine() && this.#draw(image, width, height, top),
      ack: (seq) => mine() && this.tell({ t: "ack", seq }),
      refresh: () => mine() && this.tell({ t: "refresh" }),
      fallback: () => {
        if (!mine() || !this.#video) return;
        this.#video = false;
        this.look();
      },
    });
    this.#player = player;
    try {
      const session = await api.connect(password, {
        says: (told) => {
          if (mine()) this.#hear(told);
        },
        picture: (frame) => {
          if (mine()) player.take(frame);
        },
        sound: (frame) => {
          if (mine()) this.#speaker.play(frame);
        },
      });
      if (mine()) this.#live(session);
    } catch (e) {
      if (mine()) this.#failed(e);
    }
  }

  retry() {
    this.phase = "connecting";
    this.#limit = WAIT_FOR_NETWORK;
    void this.connect(false);
  }

  async answer(text: string) {
    const before = this.phase;
    this.phase = "connecting";
    try {
      await api.step(text);
    } catch (e) {
      this.phase = before;
      showToast("error", explain(e));
    }
  }

  quit() {
    this.close();
    void api.leave();
  }

  close() {
    this.#turn += 1;
    clearTimeout(this.#retry);
    this.#queue?.close();
    this.#player?.close();
    this.#speaker.close();
  }

  tell(message: ToHost) {
    this.#queue?.tell(message);
  }

  look() {
    this.tell({
      t: "video",
      display: this.display,
      quality: this.prefs.quality,
      h264: this.#video,
      paused: document.hidden && !this.recording,
    });
  }

  show(display: number) {
    this.display = display;
    this.cursor = null;
    this.look();
  }

  prefer(change: Partial<Prefs>) {
    const before = this.prefs;
    this.prefs = { ...before, ...change };
    localStorage.setItem(PREFS, JSON.stringify(this.prefs));
    if (this.prefs.quality !== before.quality) this.look();
    if (this.prefs.sound !== before.sound) this.#listen();
    if (this.prefs.mode !== before.mode || this.prefs.swap !== before.swap) this.#newKeyboard();
    if (this.prefs.clipboard !== before.clipboard) void this.focus(true);
  }

  async focus(on: boolean) {
    if (this.phase !== "live") return;
    if (!on) this.letGo();
    await api.focus(on, this.prefs.clipboard && this.grant.clipboard).catch(() => {});
  }

  letGo() {
    this.#typed = "";
    for (const message of this.#keyboard?.blur() ?? []) this.tell(message);
  }

  move(x: number, y: number) {
    if (!this.controls) return;
    this.#mine = { x, y, at: Date.now() };
    this.theirs = false;
    this.tell({ t: "move", x, y });
  }

  button(x: number, y: number, button: number, down: boolean) {
    this.#speaker.wake();
    if (!this.controls) return;
    this.#mine = { x, y, at: Date.now() };
    this.theirs = false;
    if (down) {
      this.#typed = "";
      for (const message of this.#keyboard?.pointer() ?? []) this.tell(message);
    }
    this.tell({ t: "button", x, y, button, down });
  }

  wheel(dx: number, dy: number) {
    if (!this.controls) return;
    for (const message of this.#keyboard?.pointer() ?? []) this.tell(message);
    this.tell({ t: "wheel", dx, dy });
  }

  keydown(e: KeyboardEvent, field: HTMLTextAreaElement) {
    if (!this.controls || !this.#keyboard) return;
    const press = pressOf(e);
    const { send, take } = this.#keyboard.down(press);
    if (take) {
      e.preventDefault();
      field.value = "";
      this.#typed = "";
    }
    if (this.#pastes(e)) void this.#paste(send);
    else for (const message of send) this.tell(message);
  }

  keyup(e: KeyboardEvent) {
    if (!this.controls || !this.#keyboard) return;
    const { send, take } = this.#keyboard.up(pressOf(e));
    if (take) e.preventDefault();
    for (const message of send) this.tell(message);
  }

  write(field: HTMLTextAreaElement) {
    if (this.controls) for (const message of typed(this.#typed, field.value)) this.tell(message);
    this.#typed = field.value;
    if (this.#typed.length > 200) {
      field.value = "";
      this.#typed = "";
    }
  }

  combo(name: Combo) {
    if (!this.controls) return;
    const full = this.reach.screen || this.reach.signedIn;
    if (name === "ctrlAltDel" && !full) showToast("info", tr("computers.says.needs_full_control"));
    else this.tell({ t: "combo", name });
  }

  privacy(on: boolean) {
    this.#wanted.privacy = on;
    this.tell({ t: "privacy", on });
  }

  blockInput(on: boolean) {
    this.#wanted.blockInput = on;
    this.tell({ t: "blockInput", on });
  }

  askSizes() {
    if (this.grant.input) this.tell({ t: "sizes", display: this.display });
  }

  resize(size: Size | null) {
    this.tell({ t: "resize", display: this.display, size });
  }

  power(action: PowerAction) {
    if (action === "restart") this.#limit = WAIT_FOR_RESTART;
    this.tell({ t: "power", action });
  }

  chat(text: string) {
    const line = text.trim();
    if (!line) return;
    this.tell({ t: "chat", text: line });
    this.#say({ mine: true, text: line, atMs: Date.now() });
  }

  open(panel: Panel | null) {
    this.panel = this.panel === panel ? null : panel;
    if (this.panel === "chat") this.unread = 0;
  }

  async record() {
    try {
      if (this.recording) {
        const path = await api.record(false);
        this.#film(false);
        this.#saved("computers.session.recorded", path);
      } else {
        await api.record(true);
        this.#film(true);
      }
    } catch (e) {
      this.#film(false);
      showToast("error", explain(e));
    }
  }

  #film(on: boolean) {
    this.recording = on;
    this.look();
  }

  async shot() {
    const canvas = this.#canvas;
    if (!canvas) return;
    try {
      const png = await new Promise<Blob | null>((done) => canvas.toBlob(done, "image/png"));
      if (!png) return;
      this.#saved("computers.session.shot_saved", await api.keepShot(await png.arrayBuffer()));
    } catch (e) {
      showToast("error", explain(e));
    }
  }

  async drop(paths: string[]) {
    const pin = this.session?.pin;
    if (!pin || paths.length === 0) return;
    try {
      const { places } = await api.manage<Places>(pin, { ask: "places" });
      const desktop = places.find((p) => p.id === "desktop")?.path ?? "~";
      await api.put(pin, paths, desktop);
      showToast("info", tr("computers.session.dropping", { name: this.name }));
    } catch (e) {
      showToast("error", explain(e));
    }
  }

  async bring() {
    const pin = this.session?.pin;
    if (!pin) return;
    this.copied = null;
    try {
      await api.get(pin, null, null);
    } catch (e) {
      showToast("error", explain(e));
    }
  }

  async switchSides() {
    try {
      await api.switchSides();
      showToast("info", tr("computers.session.switch_sent", { name: this.name }));
    } catch (e) {
      showToast("error", explain(e));
    }
  }

  happened(event: LinkEvent) {
    const pin = this.session?.pin;
    if (event.event === "hosting" && event.sessions.some((s) => s.pin === pin)) this.quit();
    if (event.event !== "transfer" || event.view.pin !== pin) return;
    const view = event.view;
    this.moving = view.phase === "running" ? view : null;
    const pasting = this.#pasting?.id === view.id ? this.#pasting : null;
    if (view.phase === "running") return;
    if (pasting) this.#pasting = null;
    if (view.phase === "failed") {
      showToast("error", say(view.error));
    } else if (view.phase === "done" && pasting) {
      if (Date.now() - pasting.since < PASTE_WAIT) this.combo("paste");
      else showToast("success", tr("computers.session.paste_again", { name: this.name }));
    } else if (view.phase === "done" && view.receiving && !view.into) {
      showToast("success", tr("computers.session.paste_here"));
    } else if (view.phase === "done") {
      showToast("success", tr("computers.session.files_done"));
    }
  }

  #pastes(e: KeyboardEvent): boolean {
    const command = currentOs() === "macos" ? e.metaKey : e.ctrlKey;
    return command && e.code === "KeyV" && !e.altKey && !e.repeat && this.grant.files && this.prefs.clipboard;
  }

  async #paste(send: ToHost[]) {
    const id = await api.pasteFiles().catch(() => null);
    if (id) {
      this.#pasting = { id, since: Date.now() };
      return;
    }
    for (const message of send) this.tell(message);
  }

  #saved(key: string, path: string) {
    showToast("success", tr(key), {
      actions: [{ label: tr("computers.show_in_folder"), onClick: () => api.reveal(path) }],
    });
  }

  #say(line: Line) {
    this.lines = [...this.lines, line].slice(-MAX_LINES);
  }

  #listen() {
    const on = this.prefs.sound && this.grant.audio && (this.session?.info.audio ?? false);
    this.tell({ t: "audio", on });
  }

  #newKeyboard() {
    if (this.#keyboard) this.letGo();
    this.#keyboard = new Keyboard({
      viewer: currentOs(),
      host: this.os,
      mode: this.prefs.mode,
      swap: this.prefs.swap,
    });
  }

  #live(session: Session) {
    this.session = session;
    this.name = session.name;
    this.grant = session.grant;
    this.displays = session.info.displays;
    this.#chooseDisplay();
    this.#queue = new InputQueue(api.tell);
    this.#newKeyboard();
    this.#tries = 0;
    this.#lostAt = 0;
    this.#limit = WAIT_FOR_NETWORK;
    this.phase = "live";
    this.look();
    this.#listen();
    if (this.#wanted.privacy) this.tell({ t: "privacy", on: true });
    if (this.#wanted.blockInput) this.tell({ t: "blockInput", on: true });
    for (const [display, size] of this.#wanted.sizes) this.tell({ t: "resize", display, size });
    void this.focus(document.hasFocus());
  }

  #chooseDisplay() {
    if (this.displays.some((d) => d.index === this.display) && this.frame.width > 0) return;
    this.display = (this.displays.find((d) => d.primary) ?? this.displays[0])?.index ?? 0;
  }

  #hear(told: Told) {
    if ("step" in told) {
      if (told.step === "asking") {
        this.number = told.number;
        this.offersPassword = told.password;
      } else if (told.step === "password") this.wrong = told.again;
      this.phase = told.step;
      return;
    }
    switch (told.t) {
      case "displays":
        this.displays = told.displays;
        if (!told.displays.some((d) => d.index === this.display) && told.displays.length > 0) {
          this.show((told.displays.find((d) => d.primary) ?? told.displays[0]).index);
        }
        break;
      case "cursor":
        if (told.display !== this.display) {
          this.cursor = null;
          break;
        }
        this.cursor = told;
        this.theirs = !this.controls || this.#movedByOthers(told);
        break;
      case "state":
        this.host = told;
        break;
      case "reach":
        this.reach = told;
        break;
      case "clipboard":
        if (told.clip.kind === "files") this.copied = told.clip;
        break;
      case "chat":
        this.#say({ mine: false, text: told.text, atMs: Date.now() });
        if (this.panel !== "chat") {
          this.unread += 1;
          showToast("info", told.text, { title: this.name });
        }
        break;
      case "grant":
        this.grant = told.grant;
        if (!told.grant.input) {
          this.letGo();
          this.pen = null;
        }
        break;
      case "sizes":
        this.sizes = told;
        if (told.changed) this.#wanted.sizes.set(told.display, told.now);
        else this.#wanted.sizes.delete(told.display);
        break;
      case "about":
        this.about = told.about;
        break;
      case "notice":
        showToast("warning", explain({ code: told.code, key: null, message: told.detail }));
        break;
      case "latency":
        this.latency = told.ms;
        break;
      case "recorded":
        this.#film(false);
        this.#saved("computers.session.recorded", told.path);
        break;
      case "recordingFailed":
        this.#film(false);
        showToast("error", say(told.reason));
        break;
      case "ended":
        this.recording = false;
        if (told.again) this.#lose();
        else this.#end(told.key ? tr(`computers.says.${told.key}`) : say(told.reason));
        break;
    }
  }

  #movedByOthers(at: { x: number; y: number }): boolean {
    const mine = this.#mine;
    return Date.now() - mine.at > 500 && Math.hypot(at.x - mine.x, at.y - mine.y) > 0.01;
  }

  #lose() {
    this.phase = "lost";
    this.latency = null;
    this.host = AT_REST;
    this.reach = NO_REACH;
    this.#queue?.close();
    this.#lostAt = Date.now();
    this.#tries = 0;
    this.#comeBack();
  }

  #comeBack() {
    const wait = retryIn(this.#tries, Date.now() - this.#lostAt, this.#limit);
    if (wait === null) {
      this.#end(tr("computers.says.lost"));
      return;
    }
    this.#tries += 1;
    this.#retry = setTimeout(() => void this.connect(false), wait);
  }

  #failed(e: unknown) {
    if (this.#lostAt > 0 && mayReturn(isFault(e) ? e.code : undefined)) {
      this.phase = "lost";
      this.#comeBack();
      return;
    }
    this.#end(explain(e));
  }

  #end(why: string) {
    this.phase = "ended";
    this.why = why;
    this.#lostAt = 0;
    this.#queue?.close();
    this.#player?.close();
  }

  #draw(image: CanvasImageSource, width: number, height: number, top: number) {
    const canvas = this.#canvas;
    if (!canvas || !this.#context) return;
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
      this.frame = { width, height };
    }
    this.#context.drawImage(image, 0, top);
  }
}
