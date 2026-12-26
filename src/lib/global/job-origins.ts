import type { GdTreeNode } from "./platform-visuals";

export type JobOrigin = { tree: GdTreeNode; outDir: string; maxHeight: number | null };

const KEEP = 20;
let kept: Record<number, JobOrigin> = {};

export function keptJobOrigins(): Record<number, JobOrigin> {
  return kept;
}

export function keepJobOrigins(origins: Record<number, JobOrigin>) {
  const recent = Object.entries(origins).sort((a, b) => Number(b[0]) - Number(a[0])).slice(0, KEEP);
  kept = Object.fromEntries(recent);
}
