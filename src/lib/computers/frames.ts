export const BANDS = 1;
export const CONFIG = 2;
export const CHUNK = 3;

const HEADER = 16;

export interface Frame {
  kind: number;
  key: boolean;
  display: number;
  seq: number;
  tsMs: number;
  width: number;
  height: number;
  body: Uint8Array<ArrayBuffer>;
}

export interface Band {
  top: number;
  height: number;
  jpeg: Uint8Array<ArrayBuffer>;
}

export interface Sound {
  rate: number;
  channels: number;
  samples: Int16Array;
}

export function parse(buffer: ArrayBuffer): Frame | null {
  if (buffer.byteLength < HEADER) return null;
  const view = new DataView(buffer);
  return {
    kind: view.getUint8(0),
    key: (view.getUint8(1) & 1) === 1,
    display: view.getUint8(2),
    seq: view.getUint32(4),
    tsMs: view.getUint32(8),
    width: view.getUint16(12),
    height: view.getUint16(14),
    body: new Uint8Array(buffer, HEADER),
  };
}

export function bands(body: Uint8Array<ArrayBuffer>): Band[] {
  const view = new DataView(body.buffer, body.byteOffset, body.byteLength);
  const found: Band[] = [];
  let at = 0;
  while (at + 8 <= body.byteLength) {
    const top = view.getUint16(at);
    const height = view.getUint16(at + 2);
    const size = view.getUint32(at + 4);
    at += 8;
    if (at + size > body.byteLength) break;
    found.push({ top, height, jpeg: body.subarray(at, at + size) });
    at += size;
  }
  return found;
}

export function codecOf(avcc: Uint8Array): string | null {
  if (avcc.length < 7 || avcc[0] !== 1) return null;
  return `avc1.${[avcc[1], avcc[2], avcc[3]].map((b) => b.toString(16).padStart(2, "0")).join("")}`;
}

export function sound(buffer: ArrayBuffer): Sound | null {
  if (buffer.byteLength < 8) return null;
  const view = new DataView(buffer);
  const rate = view.getUint32(0);
  const channels = view.getUint8(4);
  if (rate < 8000 || rate > 192000 || channels < 1 || channels > 2) return null;
  const count = Math.floor((buffer.byteLength - 8) / 2);
  return { rate, channels, samples: new Int16Array(buffer, 8, count - (count % channels)) };
}
