import { describe, expect, it } from "vitest";
import { bands, CHUNK, codecOf, parse, sound } from "./frames";

function message(kind: number, key: boolean, seq: number, body: number[]): ArrayBuffer {
  const bytes = new Uint8Array(16 + body.length);
  const view = new DataView(bytes.buffer);
  view.setUint8(0, kind);
  view.setUint8(1, key ? 1 : 0);
  view.setUint8(2, 1);
  view.setUint32(4, seq);
  view.setUint32(8, 1234);
  view.setUint16(12, 1920);
  view.setUint16(14, 1080);
  bytes.set(body, 16);
  return bytes.buffer;
}

describe("frames", () => {
  it("reads the header the other computer writes", () => {
    const frame = parse(message(CHUNK, true, 7, [9, 8]));
    expect(frame).toMatchObject({ kind: 3, key: true, display: 1, seq: 7, tsMs: 1234, width: 1920, height: 1080 });
    expect([...(frame?.body ?? [])]).toEqual([9, 8]);
    expect(parse(new ArrayBuffer(4))).toBeNull();
  });

  it("splits the picture in bands and stops at a broken one", () => {
    const body = new Uint8Array([0, 0, 0, 64, 0, 0, 0, 2, 1, 2, 0, 64, 0, 32, 0, 0, 0, 1, 3, 0, 128, 0, 1, 0, 0, 9, 9]);
    expect(bands(body).map((b) => [b.top, b.height, [...b.jpeg]])).toEqual([
      [0, 64, [1, 2]],
      [64, 32, [3]],
    ]);
  });

  it("names the codec from the stream itself", () => {
    expect(codecOf(new Uint8Array([1, 0x64, 0, 0x28, 0xff, 0xe1, 0, 12]))).toBe("avc1.640028");
    expect(codecOf(new Uint8Array([0, 1, 2]))).toBeNull();
  });

  it("reads sound and refuses what makes no sense", () => {
    const bytes = new ArrayBuffer(8 + 10);
    const view = new DataView(bytes);
    view.setUint32(0, 48000);
    view.setUint8(4, 2);
    view.setInt16(8, -2, true);
    const heard = sound(bytes);
    expect(heard).toMatchObject({ rate: 48000, channels: 2 });
    expect(heard?.samples.length).toBe(4);
    expect(heard?.samples[0]).toBe(-2);
    view.setUint32(0, 1);
    expect(sound(bytes)).toBeNull();
  });
});
