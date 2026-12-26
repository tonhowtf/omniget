import type { Channel } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { ALL, VIEW, type Computer, type FileAsk, type FileEntry, type Guests, type LinkState, type Permissions, type Preview, type Project, type Session, type Size, type ToHost, type Told, type Transfer, type Visit, type Working } from "$lib/computers/types";

type Args = Record<string, unknown>;

const scene = new URLSearchParams(location.search).get("scene") ?? "";
const HOUR = 3_600_000;
const now = Date.now();
const wait = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));

const codeOf = (pin: string) =>
  [...pin.padEnd(8, pin)]
    .slice(0, 8)
    .map((c) => (c.charCodeAt(0) % 256).toString(16).padStart(2, "0").toUpperCase())
    .join("")
    .replace(/(.{4})(?=.)/g, "$1-");

const computer = (pin: string, name: string, more: Partial<Computer>): Computer => ({
  pin,
  code: codeOf(pin),
  name,
  hostname: name,
  os: "windows",
  arch: "x86_64",
  version: "1.0.5",
  online: true,
  known: true,
  favorite: false,
  address: "192.168.0.24",
  lastSeenMs: now,
  lastSessionMs: now - 3 * HOUR,
  access: "ask",
  permissions: ALL,
  canWake: true,
  ...more,
});

const state: LinkState = {
  me: { pin: "me", name: "Studio Mac", os: "macos", arch: "aarch64", version: "1.0.5", port: 47742 },
  addresses: ["192.168.0.10"],
  port: 47742,
  halted: scene === "halted",
  keptOut: scene === "keptout",
  settings: { available: false, name: null, permissions: ALL, idleMinutes: 0, lockWhenDone: false, hasPassword: scene === "access", hasCode: false },
  computers:
    scene === "empty" || scene === "keptout"
      ? []
      : [
          computer("office", "Office notebook", { favorite: true, access: "always" }),
          computer("tower", "Tower with a very long name that does not fit", { online: false, lastSessionMs: now - 50 * HOUR, address: "192.168.0.31" }),
          computer("linux", "workshop", { os: "linux", known: false, lastSessionMs: null, canWake: false, address: "192.168.0.52" }),
        ],
  fullControl: {
    supported: ["full", "fullon", "fullold", "empty"].includes(scene),
    on: ["fullon", "fullold"].includes(scene),
    outdated: scene === "fullold",
    code: codeOf("studio"),
    viewers: ["fullon", "fullold"].includes(scene) ? ["office"] : [],
  },
  asking: [],
  hosting: scene === "hosting" ? [{ id: "h1", pin: "office", name: "Office notebook", os: "windows", address: "192.168.0.24", startedMs: now - 340_000, grant: ALL }] : [],
  desktop: { os: "macos", accessibility: false, screenRecording: scene !== "blind", guide: [] },
};
if (scene === "blind") state.desktop.accessibility = false;
else state.desktop.accessibility = true;

let guests: Guests = {
  asking: scene === "hosting" ? [] : [{ id: "a1", pin: "office", name: "Office notebook", os: "windows", address: "192.168.0.24", number: "482913", want: ALL, known: false }],
  offers: scene === "offer" ? [{ pin: "tower", name: "Tower" }] : [],
  hosting: state.hosting,
  talk: { h1: [{ mine: false, text: "Can I install the update now?", atMs: now }, { mine: true, text: "Yes, go ahead.", atMs: now }] },
  deeds: [
    { pin: "office", name: "Office notebook", area: "commands", detail: "npm test", atMs: now - 60_000 },
    { pin: "office", name: "Office notebook", area: "put", detail: "/Users/me/Desktop", atMs: now - 30_000 },
  ],
  halted: false,
};
if (scene === "offer") guests = { ...guests, asking: [] };

const idle: Project["state"] = {
  phase: "idle",
  files: 0,
  filesDone: 0,
  bytes: 0,
  bytesDone: 0,
  current: "",
  failed: [],
  historyNote: null,
  error: null,
  watching: false,
};
const project = (id: string, name: string, more: Partial<Project>): Project => ({
  id,
  name,
  local: `/Users/me/Projects/${name}`,
  pin: "office",
  remote: `C:\\Users\\me\\Projects\\${name}`,
  direction: "both",
  live: false,
  env: false,
  gitignored: false,
  extra: [],
  git: { branch: "main", head: "61352c1e0" },
  last: { atMs: now - 180_000, sent: 4, received: 1, removed: 0, waiting: null, error: null },
  computer: "Office notebook",
  online: true,
  state: idle,
  ...more,
});
let projects: Project[] =
  scene === "empty"
    ? []
    : [
        project("p1", "website", { live: true, state: { ...idle, watching: true } }),
        project("p2", "shop-api", { last: { atMs: now - 60_000, sent: 1, received: 0, removed: 0, waiting: { for: "conflicts", count: 2 }, error: null } }),
        project("p3", "photos", {
          direction: "send",
          git: null,
          state: { ...idle, phase: "copying", files: 240, filesDone: 81, bytes: 912_000_000, bytesDone: 310_000_000, current: "2026/december/IMG_4411.CR3" },
        }),
        project("p4", "notes", { pin: "tower", computer: "Tower", online: false, last: { atMs: now, sent: 0, received: 0, removed: 0, waiting: null, error: "LINK_NOT_ALLOWED: that computer did not allow this" } }),
      ];

const preview: Preview = {
  totals: { send: 12, sendBytes: 482_000, receive: 3, receiveBytes: 91_000, removeHere: 1, removeThere: 0, conflicts: 2, same: 418 },
  send: [
    { path: "src/routes/checkout.ts", size: 8_120, new: true },
    { path: "src/lib/price.ts", size: 2_410, new: false },
  ],
  receive: [{ path: "public/hero.webp", size: 88_000, new: true }],
  removeHere: ["src/old/legacy.ts"],
  removeThere: [],
  conflicts: [
    { path: "README.md", why: "bothChanged", here: [4_100, now - HOUR], there: [4_350, now - 600_000] },
    { path: "src/config.ts", why: "deletedThere", here: [900, now - 2 * HOUR], there: null },
  ],
  impossible: [],
  notesHere: ["packages/checkout: this folder has its own git repository"],
  notesThere: [],
  git: { state: "there", from: { branch: "main", head: "11aa22bb" }, to: { branch: "main", head: "61352c1e" }, create: false },
  manyDeletes: false,
};

const file = (name: string, more: Partial<FileEntry> = {}): FileEntry => ({ name, dir: false, link: false, hidden: name.startsWith("."), size: 24_000, modifiedMs: now - 5 * HOUR, ...more });
const listing = [
  ...["Desktop", "Documents", "Downloads", "Projects"].map((n) => file(n, { dir: true, size: 0 })),
  file("invoice-december.pdf", { size: 184_320 }),
  file("backup.zip", { size: 1_812_000_000 }),
  file(".gitconfig", { size: 410 }),
  ...Array.from({ length: 300 }, (_, i) => file(`photo ${String(i + 1).padStart(3, "0")}.jpg`, { size: 3_100_000 + i * 991 })),
];

let transfers: Transfer[] = [];

function manage({ pin, ask }: Args) {
  const { ask: what, path } = ask as { ask: FileAsk["ask"]; path?: string };
  const windows = pin !== null;
  if (scene === "closed" && windows) throw { code: "LINK_NOT_ALLOWED", key: "not_allowed", message: "" };
  const home = windows ? "C:\\Users\\me" : "/Users/me";
  if (what === "places") {
    const at = (name: string) => home + (windows ? "\\" : "/") + name;
    const places = [{ id: "home", path: home }, { id: "desktop", path: at("Desktop") }, { id: "downloads", path: at("Downloads") }];
    return { places: windows ? [...places, { id: "drive", path: "C:\\" }] : places, separator: windows ? "\\" : "/" };
  }
  if (what !== "list") return {};
  const top = path === "~" ? home : (path ?? home);
  const at = Math.max(top.lastIndexOf("/"), top.lastIndexOf("\\"));
  return { path: top, parent: at > 0 ? top.slice(0, at) : null, entries: listing, truncated: false };
}

function move(receiving: boolean, title: string, pin: string): string {
  const id = `t${transfers.length + 1}`;
  const view: Transfer = {
    id,
    pin,
    computer: "Office notebook",
    receiving,
    title,
    into: null,
    phase: "running",
    error: null,
    startedMs: Date.now(),
    results: [],
    files: 1,
    filesDone: 0,
    bytes: 100_000_000,
    bytesDone: 0,
    current: title,
    skipped: 0,
  };
  transfers = [view, ...transfers];
  void (async () => {
    for (let i = 1; i <= 10; i++) {
      await wait(350);
      const next: Transfer = { ...view, bytesDone: i * 10_000_000, phase: i === 10 ? "done" : "running", results: ["/Users/me/Downloads/file"] };
      transfers = transfers.map((t) => (t.id === id ? next : t));
      await emit("link://event", { event: "transfer", view: next });
    }
  })();
  return id;
}

async function desktop(): Promise<ArrayBuffer> {
  const [width, height] = [1920, 1080];
  const canvas = Object.assign(document.createElement("canvas"), { width, height });
  const c = canvas.getContext("2d")!;
  const sky = c.createLinearGradient(0, 0, width, height);
  sky.addColorStop(0, "#0b3d91");
  sky.addColorStop(1, "#2fa4e7");
  c.fillStyle = sky;
  c.fillRect(0, 0, width, height);
  const box = (x: number, y: number, w: number, h: number, title: string) => {
    c.fillStyle = "#fff";
    c.fillRect(x, y, w, h);
    c.fillStyle = "#e6e6e6";
    c.fillRect(x, y, w, 44);
    c.fillStyle = "#222";
    c.font = "22px system-ui";
    c.fillText(title, x + 16, y + 30);
  };
  box(220, 130, 900, 620, "Notes");
  c.fillText("Shopping list", 250, 220);
  box(980, 420, 700, 440, "Downloads");
  c.fillStyle = "rgba(20,24,34,.92)";
  c.fillRect(0, height - 64, width, 64);
  c.fillStyle = "#6cb7ff";
  for (let i = 0; i < 7; i++) c.fillRect(780 + i * 58, height - 52, 40, 40);
  const jpeg = await new Promise<Blob | null>((done) => canvas.toBlob(done, "image/jpeg", 0.85));
  const body = new Uint8Array(await jpeg!.arrayBuffer());
  const out = new Uint8Array(16 + 8 + body.length);
  const view = new DataView(out.buffer);
  view.setUint8(0, 1);
  view.setUint32(4, 1);
  view.setUint16(12, width);
  view.setUint16(14, height);
  view.setUint16(16, 0);
  view.setUint16(18, height);
  view.setUint32(20, body.length);
  out.set(body, 24);
  return out.buffer;
}

let answered: (text: string) => void = () => {};
let hears: (message: Told) => void = () => {};

const USUAL: Size = { width: 1920, height: 1080 };
let chosen: Size | null = null;

function obey({ messages }: Args) {
  for (const message of messages as ToHost[]) {
    if (message.t === "resize") chosen = message.size;
    if (message.t === "sizes" || message.t === "resize") {
      const sizes = [[2560, 1440], [1920, 1080], [1680, 1050], [1600, 900], [1280, 800], [1280, 720], [1024, 768]].map(([width, height]) => ({ width, height }));
      hears({ t: "sizes", display: message.display, sizes, now: chosen ?? USUAL, changed: chosen !== null });
    }
    if (message.t === "about") {
      hears({
        t: "about",
        about: {
          system: "Windows 11 Pro",
          user: "someone",
          processor: "Intel(R) Core(TM) i7-12700H",
          cores: 20,
          memory: 34_082_430_976,
          memoryFree: 18_253_611_008,
          disks: [
            { name: "C:\\", total: 511_050_772_480, free: 127_403_290_624 },
            { name: "D:\\", total: 1_000_203_091_968, free: 702_994_100_224 },
          ],
          onSinceMs: now - 31 * HOUR,
          addresses: ["192.168.0.12"],
        },
      });
    }
  }
}

async function connect({ password, says, picture }: Args): Promise<Session> {
  const tell = (message: Told) => (says as Channel<Told>).onmessage(message);
  hears = tell;
  await wait(300);
  if (scene === "ended") throw { code: "LINK_REFUSED", key: "refused", message: "the owner did not allow it" };
  if (password || scene === "password" || scene === "code") {
    tell(scene === "code" ? { step: "code" } : { step: "password", again: scene === "password" });
    await new Promise<string>((done) => (answered = done));
  } else {
    tell({ step: "asking", number: "482913", password: true });
    await wait(scene === "asking" ? 1e9 : 900);
  }
  const grant: Permissions = scene === "view" ? VIEW : ALL;
  setTimeout(() => {
    void desktop().then((frame) => (picture as Channel<ArrayBuffer>).onmessage(frame));
    tell({ t: "latency", ms: 3 });
    if (scene === "guarded" || scene === "admin") {
      tell({ t: "state", protected: scene === "guarded", outOfReach: true, blockInput: true, privacy: true, audio: false });
    }
    if (scene === "full" || scene === "alone") tell({ t: "reach", screen: true, input: true, blocked: false, signedIn: true });
    if (scene === "copied") tell({ t: "clipboard", clip: { kind: "files", names: ["report.docx", "budget.xlsx"], bytes: 482_000 } });
    if (scene === "lost") setTimeout(() => tell({ t: "ended", reason: "", key: "lost", again: true }), 1500);
  }, 200);
  const display = (index: number, primary: boolean) => ({ index, name: `Display ${index + 1}`, bounds: { x: 0, y: 0, w: 1920, h: 1080 }, width: 1920, height: 1080, scale: 1, primary });
  return {
    id: "s1",
    pin: "office",
    name: "Office notebook",
    alone: scene === "alone",
    grant,
    info: {
      card: { pin: "office", name: "Office notebook", os: "windows", arch: "x86_64", version: "1.0.5", port: 47742 },
      user: "me",
      osVersion: "11",
      displays: [display(0, true), display(1, false)],
      audio: true,
      blockInput: true,
      privacy: true,
      macs: [],
    },
  };
}

let allowed: (yes: boolean) => void = () => {};

async function ask({ text, careful, says }: Args) {
  const tell = (message: Working) => (says as Channel<Working>).onmessage(message);
  const asks = async (id: string, tool: string, input: Record<string, unknown>) => {
    tell({ t: "ask", id, tool, preview: JSON.stringify(input) });
    const yes = await new Promise<boolean>((done) => (allowed = done));
    tell({ t: "answered", id });
    if (!yes) tell({ t: "text", text: "Fine, I left it as it is." });
    return yes;
  };
  const step = async (id: string, tool: string, input: Record<string, unknown>, output: string) => {
    tell({ t: "step", id, tool, input });
    await wait(800);
    tell({ t: "done", id, ok: true, output });
  };
  const install = { command: "winget install OpenJS.NodeJS.LTS" };
  const site = {
    to: "there",
    paths: ["/Users/me/Projects/website/index.html", "/Users/me/Projects/website/style.css"],
    folder: "C:\\Users\\me\\Projects\\website",
  };
  await wait(500);
  tell({ t: "text", text: "I'll look at the screen first." });
  await step("1", "computer_look", { what: "picture" }, "");
  if (careful && !(await asks("q1", "computer_run", install))) return;
  await step("2", "computer_run", install, "Successfully installed");
  if (!(await asks("q2", "computer_copy", site))) return;
  await step("3", "computer_copy", site, "2 files");
  for (const part of ["Node is **installed**. ", "You asked: ", String(text), "\n\n- Version `24.11`\n- Ready to use"]) {
    tell({ t: "text", text: part });
    await wait(120);
  }
}

const visits: Visit[] = [
  { pin: "office", name: "Office notebook", incoming: false, startedMs: now - 3 * HOUR, endedMs: now - 2.4 * HOUR, reason: null },
  { pin: "tower", name: "Tower", incoming: true, startedMs: now - 26 * HOUR, endedMs: now - 25.9 * HOUR, reason: null },
];

export const computersFixtures: Record<string, (args: Args) => unknown> = {
  link_sentences: () => ({ "this folder has its own git repository": "history_stays" }),
  link_state: () => structuredClone(state),
  link_look: () => structuredClone(state),
  link_settings: ({ changes }) => {
    Object.assign(state.settings, changes);
    return structuredClone(state);
  },
  link_password: ({ password }) => {
    state.settings.hasPassword = password !== null;
    return structuredClone(state);
  },
  link_code_new: () => ({ secret: "JBSWY3DPEHPK3PXP", picture: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><path d="M0 0h3v3H0zM5 0h3v3H5zM0 5h3v3H0zM4 4h1v1H4zM6 5h1v2H6z"/></svg>' }),
  link_code_set: ({ secret }) => {
    state.settings.hasCode = secret !== null;
    return structuredClone(state);
  },
  link_change: ({ pin, changes }) => {
    state.computers = state.computers.map((c) => (c.pin === pin ? { ...c, ...(changes as Partial<Computer>) } : c));
    return structuredClone(state);
  },
  link_forget: ({ pin }) => {
    state.computers = state.computers.filter((c) => c.pin !== pin);
    return structuredClone(state);
  },
  link_full_control: async ({ pins }) => {
    await wait(1500);
    if (scene === "refused") throw { code: "LINK_NOT_ALLOWED", key: "not_changed", message: "" };
    state.fullControl = { ...state.fullControl, on: pins !== null, outdated: false, viewers: (pins as string[] | null) ?? [] };
    return { ...structuredClone(state), behindFirewall: false };
  },
  link_history: ({ clear }) => (clear ? [] : visits),
  link_answer: ({ id, decision }) => {
    const request = guests.asking.find((a) => a.id === id);
    guests = { ...guests, asking: guests.asking.filter((a) => a.id !== id), offers: guests.offers.filter((o) => o.pin !== id) };
    if (request && (decision as { allow: boolean }).allow) {
      guests.hosting = [{ id: "h1", pin: request.pin, name: request.name, os: request.os, address: request.address, startedMs: Date.now(), grant: request.want }];
    }
    return true;
  },
  link_kick: () => {
    guests = { ...guests, hosting: [] };
    state.hosting = [];
    return 1;
  },
  link_grant: ({ permissions }) => {
    guests = { ...guests, hosting: guests.hosting.map((h) => ({ ...h, grant: permissions as Permissions })) };
    return guests.hosting;
  },
  link_say: ({ session, text }) => {
    const lines = [...(guests.talk[String(session)] ?? []), { mine: true, text: String(text), atMs: Date.now() }];
    guests = { ...guests, talk: { ...guests.talk, [String(session)]: lines } };
    return lines;
  },
  link_guests: () => structuredClone(guests),
  link_halt: ({ on }) => (state.halted = Boolean(on)),
  link_ink: () => ({ display: 0, strokes: [{ color: "#ff3b30", width: 4, points: [[0.2, 0.3], [0.4, 0.5], [0.6, 0.32]] }] }),
  link_open: ({ to }) => {
    const value = (to as { value: string }).value;
    window.open(`/computer?pin=${value}`, "_blank");
    return null;
  },
  link_files: ({ pin }) => {
    window.open(`/computer-files?pin=${String(pin)}`, "_blank");
    return null;
  },
  link_seat: () => ({ to: { kind: "known", value: "office" }, name: "Office notebook", want: ALL, connected: false }),
  link_connect: connect,
  link_step: ({ text }) => answered(String(text)),
  link_tell: obey,
  link_focus: () => null,
  link_record: () => "/Users/me/Movies/OmniGet/Office notebook.mp4",
  link_shot: () => "/Users/me/Pictures/OmniGet/Office notebook.png",
  link_leave: () => null,
  link_switch: () => null,
  link_paste_files: () => null,
  link_manage: manage,
  link_get: ({ pin, paths }) => move(true, String((paths as string[] | null)?.[0] ?? "Clipboard"), String(pin)),
  link_put: ({ pin, paths }) => move(false, String((paths as string[])[0]), String(pin)),
  link_transfers: ({ clear }) => (clear ? (transfers = transfers.filter((t) => t.phase === "running")) : transfers),
  link_transfer_cancel: ({ id }) => {
    transfers = transfers.map((t) => (t.id === id ? { ...t, phase: "cancelled" } : t));
    return true;
  },
  link_print: () => wait(800),
  link_tunnels: () => (scene === "ports" ? [{ id: "n1", pin: "office", computer: "Office notebook", localPort: 3000, host: "localhost", port: 3000 }] : []),
  link_tunnel_open: ({ pin, localPort, host, port }) => ({ id: "n2", pin, computer: "Office notebook", localPort: localPort || port, host, port }),
  link_tunnel_close: () => true,
  link_wake: () => wait(300),
  link_offer: () => wait(300),
  link_projects: () => structuredClone(projects),
  link_project_save: ({ project: draft }) => {
    const saved = project("p9", String((draft as Project).name), { ...(draft as Project), id: "p9", last: null });
    projects = [...projects.filter((p) => p.id !== "p9"), saved];
    return saved;
  },
  link_project_remove: ({ id }) => {
    projects = projects.filter((p) => p.id !== id);
    return true;
  },
  link_project_compare: () => wait(700).then(() => (scene === "same" ? { ...preview, conflicts: [], git: { state: "none" }, totals: { ...preview.totals, send: 0, receive: 0, removeHere: 0, conflicts: 0 } } : scene === "split" ? { ...preview, manyDeletes: true, git: { state: "choose", here: { branch: "main", head: "61352c1e" }, there: { branch: "checkout", head: "9d04afbc" }, branches: true } } : preview)),
  link_project_sync: () => wait(900).then(() => ({ sent: 12, received: 3, removed: 1, failed: [], waiting: null, history: null, historyNote: null })),
  link_project_stop: () => true,
  link_project_versions: () => "/Users/me/Library/versions",
  link_ai: () => (scene === "noai" ? [] : [{ id: "claude-code", name: "Claude Code", model: "" }, { id: "codex", name: "Codex", model: "" }, { id: "omni", name: "Omni", model: "local" }]),
  link_ai_ask: ask,
  link_ai_answer: ({ allow }) => allowed(Boolean(allow)),
  link_ai_stop: () => true,
  link_ai_forget: () => null,
};

export function computersDialog(): string | undefined {
  return location.pathname.startsWith("/computers") ? "/Users/me/Projects/website" : undefined;
}
