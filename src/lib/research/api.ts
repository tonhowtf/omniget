import { invoke } from "@tauri-apps/api/core";
import type { Result, ToolName } from "./types";

export { parseError, reveal } from "$lib/devtools/api";

export interface KeyStatus {
  configured: boolean;
  key_saved: boolean;
  custom_url: string | null;
}

export function keyStatus(): Promise<KeyStatus> {
  return invoke<KeyStatus>("research_key_status");
}

export function keySet(key: string): Promise<KeyStatus> {
  return invoke<KeyStatus>("research_key_set", { key });
}

export function keyClear(): Promise<KeyStatus> {
  return invoke<KeyStatus>("research_key_clear");
}

export function customApiSet(url: string, key: string): Promise<KeyStatus> {
  return invoke<KeyStatus>("research_custom_api_set", { url, key: key.trim() || null });
}

export function customApiClear(): Promise<KeyStatus> {
  return invoke<KeyStatus>("research_custom_api_clear");
}

export function tool<T = Result>(name: ToolName, args: Record<string, unknown> = {}): Promise<T> {
  return invoke<T>("research_tool", { name, args });
}
