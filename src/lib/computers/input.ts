import type { ToHost } from "./types";

const MOST = 600;

export class InputQueue {
  #waiting: ToHost[] = [];
  #busy = false;
  #over = false;
  readonly #send: (messages: ToHost[]) => Promise<unknown>;

  constructor(send: (messages: ToHost[]) => Promise<unknown>) {
    this.#send = send;
  }

  tell(message: ToHost) {
    if (this.#over) return;
    if (!this.#merge(message)) this.#waiting.push(message);
    if (this.#waiting.length > MOST) {
      this.#waiting = this.#waiting.filter((m) => m.t !== "move" && m.t !== "wheel");
    }
    if (!this.#busy) void this.#run();
  }

  close() {
    this.#over = true;
    this.#waiting = [];
  }

  #merge(message: ToHost): boolean {
    if (message.t === "ack") {
      const at = this.#waiting.findIndex((m) => m.t === "ack");
      if (at < 0) return false;
      this.#waiting[at] = message;
      return true;
    }
    const last = this.#waiting.at(-1);
    if (message.t === "move" && last?.t === "move") {
      this.#waiting[this.#waiting.length - 1] = message;
      return true;
    }
    if (message.t === "wheel" && last?.t === "wheel") {
      this.#waiting[this.#waiting.length - 1] = { t: "wheel", dx: last.dx + message.dx, dy: last.dy + message.dy };
      return true;
    }
    if (message.t === "text" && last?.t === "text") {
      this.#waiting[this.#waiting.length - 1] = { t: "text", text: last.text + message.text };
      return true;
    }
    return false;
  }

  async #run() {
    this.#busy = true;
    while (this.#waiting.length > 0) {
      const batch = this.#waiting;
      this.#waiting = [];
      try {
        await this.#send(batch);
      } catch {
        this.#waiting = this.#waiting.filter((m) => m.t !== "move");
      }
    }
    this.#busy = false;
  }
}
