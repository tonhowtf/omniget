import { invoke } from "@tauri-apps/api/core";
import { get } from "svelte/store";
import { t } from "$lib/i18n";
import type { Fault } from "./types";

const BY_CODE: Record<string, string> = {
  LINK_UNREACHABLE: "unreachable",
  LINK_WRONG_DEVICE: "wrong_device",
  LINK_VERSION: "version",
  LINK_CLOSED: "closed",
  LINK_NOT_PRIVATE: "not_private",
  LINK_TIMEOUT: "timeout",
};

let sentences: Record<string, string> = {};
let learning: Promise<void> | null = null;

export function learn(): Promise<void> {
  learning ??= invoke<Record<string, string>>("link_sentences")
    .then((all) => {
      sentences = all;
    })
    .catch(() => {
      learning = null;
    });
  return learning;
}

const tr = (key: string) => get(t)(key) as string;

export function say(text: string | null | undefined): string {
  if (!text) return "";
  const [, code, rest] = /^(LINK_[A-Z_]+): (.*)$/s.exec(text) ?? [null, "", text];
  const key = sentences[rest];
  if (key) return tr(`computers.says.${key}`);
  const [, about, reason] = /^(.+: )(.+)$/s.exec(rest) ?? [];
  if (reason && sentences[reason]) return about + tr(`computers.says.${sentences[reason]}`);
  return BY_CODE[code] ? tr(`computers.fault.${BY_CODE[code]}`) : rest;
}

export function isFault(e: unknown): e is Fault {
  return typeof e === "object" && e !== null && "code" in e && "message" in e;
}

export function explain(e: unknown): string {
  if (!isFault(e)) return say(e instanceof Error ? e.message : String(e));
  if (e.key) return tr(`computers.says.${e.key}`);
  return BY_CODE[e.code] ? tr(`computers.fault.${BY_CODE[e.code]}`) : say(e.message);
}
