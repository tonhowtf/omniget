import { sound } from "./frames";

const CUSHION = 0.06;
const LATE = 0.4;

export function startAt(now: number, next: number): number | null {
  if (next < now) return now + CUSHION;
  return next > now + LATE ? null : next;
}

export class Speaker {
  #context: AudioContext | null = null;
  #volume: GainNode | null = null;
  #next = 0;
  #level = 1;

  set level(level: number) {
    this.#level = level;
    if (this.#volume) this.#volume.gain.value = level;
  }

  play(buffer: ArrayBuffer) {
    const heard = sound(buffer);
    if (!heard || heard.samples.length === 0) return;
    const context = (this.#context ??= new AudioContext({ latencyHint: "interactive" }));
    if (!this.#volume) {
      this.#volume = context.createGain();
      this.#volume.gain.value = this.#level;
      this.#volume.connect(context.destination);
    }
    if (context.state !== "running") {
      void context.resume();
      return;
    }
    const at = startAt(context.currentTime, this.#next);
    if (at === null) return;
    const count = heard.samples.length / heard.channels;
    const piece = context.createBuffer(heard.channels, count, heard.rate);
    for (let channel = 0; channel < heard.channels; channel += 1) {
      const out = piece.getChannelData(channel);
      for (let i = 0; i < count; i += 1) out[i] = heard.samples[i * heard.channels + channel] / 32768;
    }
    const source = context.createBufferSource();
    source.buffer = piece;
    source.connect(this.#volume);
    source.start(at);
    this.#next = at + piece.duration;
  }

  wake() {
    if (this.#context?.state === "suspended") void this.#context.resume();
  }

  close() {
    void this.#context?.close();
    this.#context = null;
    this.#volume = null;
  }
}
