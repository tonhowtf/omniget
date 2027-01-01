import { describe, expect, it } from "vitest";
import { feedRadio } from "./radio-stream";

class FakeBuffer extends EventTarget {
  updating = false;
  start = 0;
  end = 0;
  log: string[] = [];
  constructor(private secondsPerChunk = 10) {
    super();
  }
  get buffered() {
    return { length: this.end > this.start ? 1 : 0, start: () => this.start, end: () => this.end } as TimeRanges;
  }
  private work(run: () => void) {
    if (this.updating) throw new Error("InvalidStateError");
    this.updating = true;
    queueMicrotask(() => {
      run();
      this.updating = false;
      this.dispatchEvent(new Event("updateend"));
    });
  }
  appendBuffer(data: BufferSource) {
    this.log.push(`append ${data.byteLength}`);
    this.work(() => (this.end += this.secondsPerChunk));
  }
  remove(from: number, to: number) {
    this.log.push(`remove ${from}-${to}`);
    this.work(() => (this.start = to));
  }
}

function reader(chunks: number[], failAtEnd = false) {
  const left = [...chunks];
  return {
    async read() {
      const size = left.shift();
      if (size !== undefined) return { value: new Uint8Array(size), done: false as const };
      if (failAtEnd) throw new Error("network");
      return { value: undefined, done: true as const };
    },
  };
}

describe("radio stream", () => {
  it("appends one piece at a time and skips empty ones", async () => {
    const buffer = new FakeBuffer();
    await feedRadio(reader([3, 0, 5]), buffer, () => 0);
    expect(buffer.log).toEqual(["append 3", "append 5"]);
  });

  it("drops audio that already played, so hours of radio stay small", async () => {
    const buffer = new FakeBuffer();
    await feedRadio(reader(Array(60).fill(1)), buffer, () => buffer.end - 5);
    expect(buffer.end).toBe(600);
    expect(buffer.end - buffer.start).toBeLessThan(80);
  });

  it("waits when it is far ahead of the listener", async () => {
    const buffer = new FakeBuffer();
    let position = 0;
    let waits = 0;
    await feedRadio(reader(Array(12).fill(1)), buffer, () => position, async () => {
      waits++;
      position += 10;
    });
    expect(waits).toBeGreaterThan(0);
    expect(buffer.end - position).toBeLessThanOrEqual(90);
  });

  it("reports a stream that breaks", async () => {
    await expect(feedRadio(reader([1], true), new FakeBuffer(), () => 0)).rejects.toThrow("network");
  });
});
