import { bands, BANDS, CHUNK, codecOf, CONFIG, parse, type Frame } from "./frames";

const STUCK = 90;
const HELD = 3;
const PATIENCE = 120;
const FAILURES = 3;

export interface Hooks {
  draw: (image: CanvasImageSource, width: number, height: number, top: number) => void;
  ack: (seq: number) => void;
  refresh: () => void;
  fallback: () => void;
}

export interface Tools {
  decoder: (init: VideoDecoderInit) => VideoDecoder;
  chunk: (init: EncodedVideoChunkInit) => EncodedVideoChunk;
  picture: (jpeg: Uint8Array<ArrayBuffer>) => Promise<ImageBitmap>;
}

const browser: Tools = {
  decoder: (init) => new VideoDecoder(init),
  chunk: (init) => new EncodedVideoChunk(init),
  picture: (jpeg) => createImageBitmap(new Blob([jpeg], { type: "image/jpeg" })),
};

export function decodesVideo(): boolean {
  return typeof VideoDecoder === "function" && typeof EncodedVideoChunk === "function";
}

export class Player {
  readonly #hooks: Hooks;
  readonly #tools: Tools;
  #decoder: VideoDecoder | null = null;
  #config: Uint8Array<ArrayBuffer> | null = null;
  #software = false;
  #waitsForKey = true;
  #newest = 0;
  #answered = 0;
  #behind = 0;
  #failures = 0;
  #shown = 0;
  #floor = 0;
  #line: Promise<void> = Promise.resolve();
  #over = false;

  constructor(hooks: Hooks, tools: Tools = browser) {
    this.#hooks = hooks;
    this.#tools = tools;
  }

  take(buffer: ArrayBuffer) {
    const frame = parse(buffer);
    if (!frame || this.#over) return;
    if (frame.kind === BANDS) this.#pictures(frame);
    else if (frame.kind === CHUNK) this.#chunk(frame);
    else if (frame.kind === CONFIG) {
      this.#config = frame.body;
      this.#answered = frame.seq;
      this.#open();
    }
  }

  close() {
    this.#over = true;
    this.#shut();
  }

  #pictures(frame: Frame) {
    this.#floor = frame.seq;
    const images = Promise.all(
      bands(frame.body).map(async (band) => ({ top: band.top, image: await this.#tools.picture(band.jpeg) })),
    );
    images.catch(() => {});
    this.#line = this.#line.then(async () => {
      try {
        for (const { top, image } of await images) {
          if (!this.#over && frame.seq >= this.#shown) this.#hooks.draw(image, frame.width, frame.height, top);
          image.close();
        }
        this.#shown = Math.max(this.#shown, frame.seq);
      } catch {
        this.#hooks.refresh();
      }
      if (!this.#over) this.#hooks.ack(frame.seq);
    });
  }

  #chunk(frame: Frame) {
    const decoder = this.#decoder;
    if (!decoder || decoder.state !== "configured" || (this.#waitsForKey && !frame.key)) {
      this.#answered = frame.seq;
      this.#hooks.ack(frame.seq);
      return;
    }
    this.#waitsForKey = false;
    this.#newest = frame.seq;
    try {
      decoder.decode(
        this.#tools.chunk({ type: frame.key ? "key" : "delta", timestamp: frame.seq * 1000, data: frame.body }),
      );
    } catch {
      this.#broke(decoder);
      return;
    }
    if (this.#newest - this.#answered > STUCK) this.#worse();
  }

  #output(decoder: VideoDecoder, image: VideoFrame) {
    if (decoder !== this.#decoder) {
      image.close();
      return;
    }
    const seq = Math.round(image.timestamp / 1000);
    this.#answered = seq;
    this.#behind = this.#newest - seq >= HELD ? this.#behind + 1 : 0;
    if (seq >= this.#floor) {
      this.#hooks.draw(image, image.displayWidth, image.displayHeight, 0);
      this.#shown = seq;
    }
    image.close();
    this.#hooks.ack(seq);
    if (this.#behind > PATIENCE && !this.#software) this.#worse();
  }

  #open() {
    this.#shut();
    const config = this.#config;
    const codec = config && codecOf(config);
    if (!codec) {
      this.#hooks.fallback();
      return;
    }
    try {
      const decoder = this.#tools.decoder({
        output: (image) => this.#output(decoder, image),
        error: () => this.#broke(decoder),
      });
      decoder.configure({
        codec,
        description: config,
        optimizeForLatency: true,
        hardwareAcceleration: this.#software ? "prefer-software" : "no-preference",
      });
      this.#decoder = decoder;
    } catch {
      this.#hooks.fallback();
      return;
    }
    this.#waitsForKey = true;
    this.#behind = 0;
  }

  #broke(decoder: VideoDecoder) {
    if (decoder !== this.#decoder) return;
    this.#failures += 1;
    if (this.#failures > FAILURES) this.#worse();
    else this.#open();
  }

  #worse() {
    if (this.#software) {
      this.#shut();
      this.#hooks.fallback();
      return;
    }
    this.#software = true;
    this.#answered = this.#newest;
    this.#open();
  }

  #shut() {
    const decoder = this.#decoder;
    this.#decoder = null;
    if (decoder && decoder.state !== "closed") decoder.close();
  }
}
