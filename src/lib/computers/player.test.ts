import { describe, expect, it } from "vitest";
import { BANDS, CHUNK, CONFIG } from "./frames";
import { Player, type Tools } from "./player";

const AVCC = [1, 0x64, 0, 0x28, 0xff, 0xe1, 0, 12];

function message(kind: number, seq: number, body: number[], key = false): ArrayBuffer {
  const bytes = new Uint8Array(16 + body.length);
  const view = new DataView(bytes.buffer);
  view.setUint8(0, kind);
  view.setUint8(1, key ? 1 : 0);
  view.setUint32(4, seq);
  view.setUint16(12, 640);
  view.setUint16(14, 480);
  bytes.set(body, 16);
  return bytes.buffer;
}

interface Fake {
  state: string;
  setup?: VideoDecoderConfig;
  decoded: { type: string; timestamp: number }[];
  output: (seq: number) => void;
  fail: () => void;
}

function stage() {
  const said: string[] = [];
  const drawn: string[] = [];
  const decoders: Fake[] = [];
  const tools: Tools = {
    decoder: (init) => {
      const fake: Fake & Record<string, unknown> = {
        state: "unconfigured",
        decoded: [],
        configure(setup: VideoDecoderConfig) {
          fake.setup = setup;
          fake.state = "configured";
        },
        decode(chunk: { type: string; timestamp: number }) {
          fake.decoded.push({ type: chunk.type, timestamp: chunk.timestamp });
        },
        close() {
          fake.state = "closed";
        },
        output: (seq) =>
          init.output({ timestamp: seq * 1000, displayWidth: 640, displayHeight: 480, close() {}, seq } as never),
        fail: () => init.error(new DOMException("broken")),
      };
      decoders.push(fake);
      return fake as never;
    },
    chunk: (init) => init as never,
    picture: async (jpeg) => ({ close() {}, first: jpeg[0] }) as never,
  };
  const player = new Player(
    {
      draw: (image, width, height, top) =>
        drawn.push(`${(image as never as { seq?: number }).seq ?? "jpeg"}@${top} ${width}x${height}`),
      ack: (seq) => said.push(`ack ${seq}`),
      refresh: () => said.push("refresh"),
      fallback: () => said.push("fallback"),
    },
    tools,
  );
  return { player, said, drawn, decoders };
}

const settle = () => new Promise((r) => setTimeout(r));

describe("player", () => {
  it("draws pictures in order and says each one arrived", async () => {
    const { player, said, drawn } = stage();
    player.take(message(BANDS, 1, [0, 0, 0, 64, 0, 0, 0, 1, 5, 0, 64, 0, 64, 0, 0, 0, 1, 6]));
    player.take(message(BANDS, 2, [0, 0, 0, 64, 0, 0, 0, 1, 7]));
    await settle();
    expect(drawn).toEqual(["jpeg@0 640x480", "jpeg@64 640x480", "jpeg@0 640x480"]);
    expect(said).toEqual(["ack 1", "ack 2"]);
  });

  it("starts at a key frame and asks for no delay", () => {
    const { player, said, drawn, decoders } = stage();
    player.take(message(CONFIG, 1, AVCC));
    player.take(message(CHUNK, 2, [1]));
    player.take(message(CHUNK, 3, [1], true));
    expect(decoders[0].setup).toMatchObject({ codec: "avc1.640028", optimizeForLatency: true });
    expect(decoders[0].decoded).toEqual([{ type: "key", timestamp: 3000 }]);
    expect(said).toEqual(["ack 2"]);
    decoders[0].output(3);
    expect(drawn).toEqual(["3@0 640x480"]);
    expect(said).toEqual(["ack 2", "ack 3"]);
  });

  it("never puts an older video frame over newer pictures", async () => {
    const { player, drawn, decoders } = stage();
    player.take(message(CONFIG, 1, AVCC));
    player.take(message(CHUNK, 2, [1], true));
    player.take(message(BANDS, 3, [0, 0, 0, 64, 0, 0, 0, 1, 5]));
    await settle();
    decoders[0].output(2);
    expect(drawn).toEqual(["jpeg@0 640x480"]);
  });

  it("opens the decoder again after an error, and gives up on video after several", () => {
    const { player, said, decoders } = stage();
    player.take(message(CONFIG, 1, AVCC));
    for (let i = 0; i < 3; i += 1) decoders.at(-1)?.fail();
    expect(decoders.length).toBe(4);
    expect(decoders.at(-1)?.setup?.hardwareAcceleration).toBe("no-preference");
    decoders.at(-1)?.fail();
    expect(decoders.at(-1)?.setup?.hardwareAcceleration).toBe("prefer-software");
    decoders.at(-1)?.fail();
    expect(said.at(-1)).toBe("fallback");
  });

  it("changes decoder when nothing comes out, then falls back to pictures", () => {
    const { player, said, decoders } = stage();
    player.take(message(CONFIG, 1, AVCC));
    for (let seq = 2; seq < 100; seq += 1) player.take(message(CHUNK, seq, [1], true));
    expect(decoders.length).toBe(2);
    expect(decoders[1].setup?.hardwareAcceleration).toBe("prefer-software");
    for (let seq = 100; seq < 200; seq += 1) player.take(message(CHUNK, seq, [1], true));
    expect(said).toContain("fallback");
  });

  it("leaves a decoder that keeps frames to itself", () => {
    const { player, decoders } = stage();
    player.take(message(CONFIG, 1, AVCC));
    for (let seq = 2; seq < 300; seq += 1) {
      player.take(message(CHUNK, seq, [1], true));
      if (seq > 6 && decoders.length === 1) decoders[0].output(seq - 4);
    }
    expect(decoders.length).toBe(2);
    expect(decoders[1].setup?.hardwareAcceleration).toBe("prefer-software");
  });

  it("stops for good when the session closes", async () => {
    const { player, drawn, decoders } = stage();
    player.take(message(CONFIG, 1, AVCC));
    player.close();
    expect(decoders[0].state).toBe("closed");
    player.take(message(BANDS, 2, [0, 0, 0, 64, 0, 0, 0, 1, 5]));
    await settle();
    expect(drawn).toEqual([]);
  });
});
