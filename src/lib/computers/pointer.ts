import type { Size } from "./types";

export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

const SHAPES = [
  "default",
  "text",
  "pointer",
  "wait",
  "progress",
  "crosshair",
  "move",
  "nwse-resize",
  "nesw-resize",
  "ew-resize",
  "ns-resize",
  "not-allowed",
  "help",
];

export const shaped = (shape: string) => (SHAPES.includes(shape) ? shape : "default");

const LINE = 100 / 3;
const PAGE = 800;

const inside = (v: number) => (Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 0);

export function place(e: { clientX: number; clientY: number }, box: Box): { x: number; y: number } {
  return { x: inside((e.clientX - box.left) / box.width), y: inside((e.clientY - box.top) / box.height) };
}

export function scroll(e: { deltaX: number; deltaY: number; deltaMode: number }): {
  dx: number;
  dy: number;
} {
  const unit = e.deltaMode === 1 ? LINE : e.deltaMode === 2 ? PAGE : 1;
  return { dx: e.deltaX * unit, dy: e.deltaY * unit };
}

export function fitted(frame: Size, room: Size): Size {
  if (!frame.width || !frame.height || !room.width || !room.height) return { width: 0, height: 0 };
  const scale = Math.min(room.width / frame.width, room.height / frame.height);
  return { width: Math.round(frame.width * scale), height: Math.round(frame.height * scale) };
}

export function closest(sizes: readonly Size[], room: Size): Size | null {
  if (!room.width || !room.height) return null;
  const apart = (size: Size) =>
    Math.abs(Math.log(size.width / room.width)) + Math.abs(Math.log(size.height / room.height));
  return sizes.reduce<Size | null>((best, size) => (!best || apart(size) < apart(best) ? size : best), null);
}
