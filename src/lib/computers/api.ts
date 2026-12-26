import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  Access,
  Clash,
  Computer,
  FileAsk,
  Guests,
  Helper,
  Hosted,
  Line,
  LinkEvent,
  LinkState,
  Outcome,
  Permissions,
  Preview,
  Project,
  ProjectDraft,
  Seat,
  Session,
  Stroke,
  SyncRequest,
  To,
  ToHost,
  Told,
  Transfer,
  Tunnel,
  Visit,
  Working,
} from "./types";

export interface SettingsChange {
  available?: boolean;
  name?: string;
  permissions?: Permissions;
  idleMinutes?: number;
  lockWhenDone?: boolean;
}

export type ComputerChange = Partial<Pick<Computer, "name" | "favorite" | "permissions">> & { access?: Access };

export interface Decision {
  allow: boolean;
  always?: boolean;
  block?: boolean;
  permissions?: Permissions;
}

export const state = () => invoke<LinkState>("link_state");
export const look = (on: boolean) => invoke<LinkState>("link_look", { on });
export const setSettings = (changes: SettingsChange) => invoke<LinkState>("link_settings", { changes });
export const setPassword = (password: string | null) => invoke<LinkState>("link_password", { password });
export const newCode = () => invoke<{ secret: string; picture: string }>("link_code_new");
export const setCode = (secret: string | null, code: string | null) =>
  invoke<LinkState>("link_code_set", { secret, code });
export const change = (pin: string, changes: ComputerChange) => invoke<LinkState>("link_change", { pin, changes });
export const forget = (pin: string) => invoke<LinkState>("link_forget", { pin });
export const fullControl = (pins: string[] | null, language: string) =>
  invoke<LinkState & { behindFirewall: boolean }>("link_full_control", { pins, language });
export const history = (clear = false) => invoke<Visit[]>("link_history", { clear });

export const answer = (id: string, decision: Decision) => invoke<boolean>("link_answer", { id, decision });
export const kick = (session: string | null) => invoke<number>("link_kick", { session });
export const regrant = (session: string, permissions: Permissions) =>
  invoke<Hosted[]>("link_grant", { session, permissions });
export const say = (session: string, text: string) => invoke<Line[]>("link_say", { session, text });
export const guests = (height: number | null) => invoke<Guests>("link_guests", { height });
export const halt = (on: boolean) => invoke<boolean>("link_halt", { on });
export const drawing = () => invoke<{ display: number; strokes: Stroke[] }>("link_ink");

export const open = (to: To, want: Permissions) => invoke<void>("link_open", { to, want });
export const seat = () => invoke<Seat>("link_seat");
export const step = (text: string | null) => invoke<void>("link_step", { text });
export const tell = (messages: ToHost[]) => invoke<void>("link_tell", { messages });
export const focus = (on: boolean, clipboard: boolean) => invoke<void>("link_focus", { on, clipboard });
export const record = (on: boolean) => invoke<string>("link_record", { on });
export const keepShot = (png: ArrayBuffer) => invoke<string>("link_shot", new Uint8Array(png));
export const leave = () => invoke<void>("link_leave");
export const switchSides = () => invoke<void>("link_switch");
export const pasteFiles = () => invoke<string | null>("link_paste_files");

export const helpers = () => invoke<Helper[]>("link_ai");
export function askHelper(
  pin: string,
  helper: string,
  text: string,
  careful: boolean,
  heard: (event: Working) => void,
): Promise<void> {
  const says = new Channel<Working>();
  says.onmessage = heard;
  return invoke("link_ai_ask", { pin, helper, text, careful, says });
}
export const answerHelper = (pin: string, id: string, allow: boolean) =>
  invoke<void>("link_ai_answer", { pin, id, allow });
export const stopHelper = (pin: string) => invoke<boolean>("link_ai_stop", { pin });
export const forgetHelper = (pin: string) => invoke<void>("link_ai_forget", { pin });

export const openFiles = (pin: string) => invoke<void>("link_files", { pin });
export const manage = <T>(pin: string | null, ask: FileAsk) => invoke<T>("link_manage", { pin, ask });
export const get = (pin: string, paths: string[] | null, into: string | null, clash?: Clash) =>
  invoke<string>("link_get", { pin, paths, into, clash });
export const put = (pin: string, paths: string[], into: string, clash?: Clash) =>
  invoke<string>("link_put", { pin, paths, into, clash });
export const transfers = (clear = false) => invoke<Transfer[]>("link_transfers", { clear });
export const cancelTransfer = (id: string) => invoke<boolean>("link_transfer_cancel", { id });
export const print = (pin: string, path: string) => invoke<void>("link_print", { pin, path });

export const tunnels = () => invoke<Tunnel[]>("link_tunnels");
export const openTunnel = (pin: string, localPort: number, host: string, port: number) =>
  invoke<Tunnel>("link_tunnel_open", { pin, localPort, host, port });
export const closeTunnel = (id: string) => invoke<boolean>("link_tunnel_close", { id });

export const wake = (pin: string) => invoke<void>("link_wake", { pin });
export const offer = (pin: string) => invoke<void>("link_offer", { pin });

export const projects = () => invoke<Project[]>("link_projects");
export const saveProject = (project: ProjectDraft) => invoke<Project>("link_project_save", { project });
export const removeProject = (id: string) => invoke<boolean>("link_project_remove", { id });
export const compareProject = (id: string) => invoke<Preview>("link_project_compare", { id });
export const syncProject = (id: string, request: SyncRequest) =>
  invoke<Outcome>("link_project_sync", { id, request });
export const stopProject = (id: string) => invoke<boolean>("link_project_stop", { id });
export const projectVersions = (id: string) => invoke<string>("link_project_versions", { id });

export const allowScreen = () => invoke<void>("capture_open_privacy", { kind: "screen" });
export const allowNetwork = () => invoke<void>("capture_open_privacy", { kind: "network" });
export const allowInput = () => invoke<void>("dictation_open_privacy", { pane: "accessibility" });

export const reveal = (path: string) => invoke<void>("reveal_file", { path });

export interface Lanes {
  says: (told: Told) => void;
  picture: (frame: ArrayBuffer) => void;
  sound: (frame: ArrayBuffer) => void;
}

function bytes(frame: unknown): ArrayBuffer {
  return frame instanceof ArrayBuffer ? frame : new Uint8Array(frame as number[]).buffer;
}

export function connect(password: boolean, lanes: Lanes): Promise<Session> {
  const says = new Channel<Told>(lanes.says);
  const picture = new Channel<unknown>((frame) => lanes.picture(bytes(frame)));
  const sound = new Channel<unknown>((frame) => lanes.sound(bytes(frame)));
  return invoke<Session>("link_connect", { password, says, picture, sound });
}

export function onLink(heard: (event: LinkEvent) => void): () => void {
  let over = false;
  let stop: UnlistenFn | undefined;
  void listen<LinkEvent>("link://event", (e) => heard(e.payload)).then((off) => {
    if (over) off();
    else stop = off;
  });
  return () => {
    over = true;
    stop?.();
  };
}
