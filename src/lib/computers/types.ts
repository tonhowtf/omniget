export const PERMISSIONS = [
  "screen",
  "input",
  "audio",
  "clipboard",
  "files",
  "commands",
  "tunnel",
  "power",
  "blockInput",
  "privacy",
  "record",
] as const;

export type Permission = (typeof PERMISSIONS)[number];
export type Permissions = Record<Permission, boolean>;

export function grant(allowed: readonly Permission[]): Permissions {
  return Object.fromEntries(PERMISSIONS.map((p) => [p, allowed.includes(p)])) as Permissions;
}

export const ALL: Permissions = grant(PERMISSIONS);
export const VIEW: Permissions = grant(["screen", "audio"]);

export type Access = "ask" | "always" | "never";

export interface Card {
  pin: string;
  name: string;
  os: string;
  arch: string;
  version: string;
  port: number;
}

export interface Computer {
  pin: string;
  code: string;
  name: string;
  hostname: string;
  os: string;
  arch: string;
  version: string;
  online: boolean;
  known: boolean;
  favorite: boolean;
  address: string | null;
  lastSeenMs: number;
  lastSessionMs: number | null;
  access: Access;
  permissions: Permissions;
  canWake: boolean;
}

export interface AskRequest {
  id: string;
  pin: string;
  name: string;
  os: string;
  address: string;
  number: string;
  want: Permissions;
  known: boolean;
}

export interface Hosted {
  id: string;
  pin: string;
  name: string;
  os: string;
  address: string;
  startedMs: number;
  grant: Permissions;
}

export interface Settings {
  available: boolean;
  name: string | null;
  permissions: Permissions;
  idleMinutes: number;
  lockWhenDone: boolean;
  hasPassword: boolean;
  hasCode: boolean;
}

export interface DesktopPermissions {
  os: string;
  accessibility: boolean;
  screenRecording: boolean;
  guide: string[];
}

export interface FullControl {
  supported: boolean;
  on: boolean;
  outdated: boolean;
  code: string;
  viewers: string[];
}

export interface LinkState {
  me: Card;
  addresses: string[];
  port: number | null;
  halted: boolean;
  keptOut: boolean;
  settings: Settings;
  computers: Computer[];
  fullControl: FullControl;
  asking: AskRequest[];
  hosting: Hosted[];
  desktop: DesktopPermissions;
}

export interface Visit {
  pin: string;
  name: string;
  incoming: boolean;
  startedMs: number;
  endedMs: number | null;
  reason: string | null;
}

export interface Line {
  mine: boolean;
  text: string;
  atMs: number;
}

export interface Deed {
  pin: string;
  name: string;
  area: string;
  detail: string;
  atMs: number;
}

export interface Guests {
  asking: AskRequest[];
  offers: { pin: string; name: string }[];
  hosting: Hosted[];
  talk: Record<string, Line[]>;
  deeds: Deed[];
  halted: boolean;
}

export type To = { kind: "known" | "address" | "offer"; value: string };

export interface Seat {
  to: To;
  name: string;
  want: Permissions;
  connected: boolean;
}

export interface Display {
  index: number;
  name: string;
  bounds: { x: number; y: number; w: number; h: number };
  width: number;
  height: number;
  scale: number;
  primary: boolean;
}

export interface Size {
  width: number;
  height: number;
}

export interface Sizes {
  display: number;
  sizes: Size[];
  now: Size;
  changed: boolean;
}

export interface About {
  system: string;
  user: string;
  processor: string;
  cores: number;
  memory: number;
  memoryFree: number;
  disks: { name: string; total: number; free: number }[];
  onSinceMs: number;
  addresses: string[];
}

export interface HostInfo {
  card: Card;
  user: string;
  osVersion: string;
  displays: Display[];
  audio: boolean;
  blockInput: boolean;
  privacy: boolean;
  macs: string[];
}

export interface Session {
  id: string;
  pin: string;
  name: string;
  grant: Permissions;
  info: HostInfo;
  alone: boolean;
}

export type Quality = "best" | "balanced" | "fast";
export type PowerAction = "lock" | "signOut" | "restart" | "shutDown" | "sleep";
export type Combo =
  | "ctrlAltDel"
  | "taskManager"
  | "start"
  | "switchApp"
  | "showDesktop"
  | "closeWindow"
  | "printScreen"
  | "run"
  | "files"
  | "copy"
  | "paste";

export interface Stroke {
  color: string;
  width: number;
  points: [number, number][];
}

export type Clip =
  | { kind: "text"; text: string }
  | { kind: "image"; width: number; height: number }
  | { kind: "files"; names: string[]; bytes: number };

export type ToHost =
  | { t: "video"; display: number; quality: Quality; h264: boolean; paused: boolean }
  | { t: "ack"; seq: number }
  | { t: "refresh" }
  | { t: "move"; x: number; y: number }
  | { t: "button"; x: number; y: number; button: number; down: boolean }
  | { t: "wheel"; dx: number; dy: number }
  | { t: "key"; code: string; down: boolean }
  | { t: "text"; text: string }
  | { t: "release" }
  | { t: "combo"; name: Combo }
  | { t: "clipboard"; clip: Clip }
  | { t: "audio"; on: boolean }
  | { t: "chat"; text: string }
  | { t: "draw"; stroke: Stroke }
  | { t: "clearDrawing" }
  | { t: "blockInput"; on: boolean }
  | { t: "privacy"; on: boolean }
  | { t: "power"; action: PowerAction }
  | { t: "sizes"; display: number }
  | { t: "resize"; display: number; size: Size | null }
  | { t: "about" };

export interface HostState {
  protected: boolean;
  outOfReach: boolean;
  blockInput: boolean;
  privacy: boolean;
  audio: boolean;
}

export interface Reach {
  screen: boolean;
  input: boolean;
  blocked: boolean;
  signedIn: boolean;
}

export type Told =
  | { step: "asking"; number: string; password: boolean }
  | { step: "password"; again: boolean }
  | { step: "code" }
  | { t: "displays"; displays: Display[] }
  | { t: "video"; display: number; width: number; height: number; h264: boolean; encoder: string }
  | { t: "cursor"; x: number; y: number; display: number; shape: string }
  | ({ t: "state" } & HostState)
  | ({ t: "reach" } & Reach)
  | { t: "clipboard"; clip: Clip }
  | { t: "chat"; text: string }
  | { t: "grant"; grant: Permissions }
  | { t: "notice"; code: string; detail: string }
  | ({ t: "sizes" } & Sizes)
  | { t: "about"; about: About }
  | { t: "pong"; id: number }
  | { t: "bye"; reason: string }
  | { t: "latency"; ms: number }
  | { t: "recorded"; path: string }
  | { t: "recordingFailed"; reason: string }
  | { t: "ended"; reason: string; key: string | null; again: boolean };

export type PlaceId = "home" | "desktop" | "documents" | "downloads" | "pictures" | "videos" | "drive";

export interface Place {
  id: PlaceId;
  path: string;
}

export interface Places {
  places: Place[];
  separator: string;
}

export interface FileEntry {
  name: string;
  dir: boolean;
  link: boolean;
  hidden: boolean;
  size: number;
  modifiedMs: number | null;
}

export interface Listing {
  path: string;
  parent: string | null;
  entries: FileEntry[];
  truncated: boolean;
}

export type FileAsk =
  | { ask: "places" }
  | { ask: "list"; path: string }
  | { ask: "makeDir"; path: string }
  | { ask: "rename"; path: string; to: string }
  | { ask: "trash"; paths: string[] };

export type Clash = "keepBoth" | "replace" | "skip";

export interface Transfer {
  id: string;
  pin: string;
  computer: string;
  receiving: boolean;
  title: string;
  into: string | null;
  phase: "running" | "done" | "failed" | "cancelled";
  error: string | null;
  startedMs: number;
  results: string[];
  files: number;
  filesDone: number;
  bytes: number;
  bytesDone: number;
  current: string;
  skipped: number;
}

export interface Tunnel {
  id: string;
  pin: string;
  computer: string;
  localPort: number;
  host: string;
  port: number;
}

export type Direction = "both" | "send" | "receive";

export interface Mark {
  branch: string | null;
  head: string | null;
}

export interface ProjectDraft {
  id: string;
  name: string;
  local: string;
  pin: string;
  remote: string;
  direction: Direction;
  live: boolean;
  env: boolean;
  gitignored: boolean;
  extra: string[];
}

export type Waiting =
  | { for: "conflicts"; count: number }
  | { for: "deletes"; count: number }
  | { for: "history"; here: Mark; there: Mark; branches: boolean };

export interface Project extends ProjectDraft {
  git: Mark | null;
  last: {
    atMs: number;
    sent: number;
    received: number;
    removed: number;
    waiting: Waiting | null;
    error: string | null;
  } | null;
  computer: string;
  online: boolean;
  state: {
    phase: "idle" | "comparing" | "copying" | "history";
    files: number;
    filesDone: number;
    bytes: number;
    bytesDone: number;
    current: string;
    failed: [string, string][];
    historyNote: string | null;
    error: string | null;
    watching: boolean;
  };
}

export type Choice = "here" | "there" | "both";

export interface SyncRequest {
  choices?: Record<string, Choice>;
  all?: Choice;
  deletes?: number;
  history?: "here" | "there" | "skip";
}

export interface FileLine {
  path: string;
  size: number;
  new: boolean;
}

export interface ConflictLine {
  path: string;
  why: "bothChanged" | "bothNew" | "deletedHere" | "deletedThere";
  here: [number, number] | null;
  there: [number, number] | null;
}

export type GitPlan =
  | { state: "none" }
  | { state: "same"; mark: Mark }
  | { state: "there" | "here"; from: Mark; to: Mark; create: boolean }
  | { state: "choose"; here: Mark; there: Mark; branches: boolean }
  | { state: "skip"; reason: string };

export interface Preview {
  totals: {
    send: number;
    sendBytes: number;
    receive: number;
    receiveBytes: number;
    removeHere: number;
    removeThere: number;
    conflicts: number;
    same: number;
  };
  send: FileLine[];
  receive: FileLine[];
  removeHere: string[];
  removeThere: string[];
  conflicts: ConflictLine[];
  impossible: string[];
  notesHere: string[];
  notesThere: string[];
  git: GitPlan;
  manyDeletes: boolean;
}

export interface Outcome {
  sent: number;
  received: number;
  removed: number;
  failed: [string, string][];
  waiting: Waiting | null;
  history: Mark | null;
  historyNote: string | null;
}

export interface Fault {
  code: string;
  key: string | null;
  message: string;
}

export type LinkEvent =
  | { event: "nearby" }
  | { event: "asking"; request: AskRequest }
  | { event: "askClosed"; id: string }
  | { event: "hosting"; sessions: Hosted[] }
  | { event: "chat"; session: string; name: string; text: string }
  | { event: "offered"; pin: string; name: string }
  | { event: "again"; window: string }
  | { event: "activity"; pin: string; name: string; area: string; detail: string }
  | { event: "transfer"; view: Transfer }
  | { event: "project"; id: string };

export interface Helper {
  id: string;
  name: string;
  model: string;
}

export type Working =
  | { t: "text"; text: string }
  | { t: "step"; id: string; tool: string; input: Record<string, unknown> | null }
  | { t: "done"; id: string; ok: boolean; output: string }
  | { t: "ask"; id: string; tool: string; preview: string }
  | { t: "answered"; id: string };
