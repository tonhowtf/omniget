import type { CIconName } from "#components/computers/CIcon.svelte";
import { formatBytes } from "$lib/download-format";
import type { Size } from "./types";

const SYSTEMS: Record<string, string> = { windows: "Windows", macos: "macOS", linux: "Linux" };
const DEFAULT_PORT = 47742;

export const systemName = (os: string): string => SYSTEMS[os] ?? os;
export const systemIcon = (os: string): CIconName => (os === "macos" ? "laptop" : "monitor");

export const leftToRight = (text: string): string => `\u2066${text}\u2069`;
export const shownSize = (bytes: number): string => leftToRight(formatBytes(bytes));
export const shownPixels = ({ width, height }: Size): string => leftToRight(`${width} × ${height}`);

export function shownAddress(ip: string, port: number | null): string {
  return port && port !== DEFAULT_PORT ? `${ip}:${port}` : ip;
}
