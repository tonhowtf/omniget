import { invoke } from "@tauri-apps/api/core";
import type { DependencyStatus } from "#components/settings/settings-helpers.ts";
import { engineDependencies } from "$lib/engine-dependencies";

let missingTools = $state<string[]>([]);
let checkId = 0;

export function getMissingEngineTools(): readonly string[] {
  return missingTools;
}

export async function refreshEngineStatus(): Promise<DependencyStatus[] | null> {
  const id = ++checkId;
  const engine = await invoke<DependencyStatus[]>("check_dependencies")
    .then((rows) => engineDependencies(rows))
    .catch(() => null);
  if (id === checkId && engine) {
    missingTools = engine.filter((dep) => !dep.installed).map((dep) => dep.name);
  }
  return engine;
}
