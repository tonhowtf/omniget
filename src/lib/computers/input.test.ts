import { describe, expect, it } from "vitest";
import { InputQueue } from "./input";
import type { ToHost } from "./types";

function held() {
  const sent: ToHost[][] = [];
  const doors: (() => void)[] = [];
  const queue = new InputQueue((messages) => {
    sent.push(messages);
    return new Promise<void>((open) => doors.push(open));
  });
  const settle = async () => {
    doors.shift()?.();
    await new Promise((r) => setTimeout(r));
  };
  return { queue, sent, settle };
}

describe("input queue", () => {
  it("sends the first message at once and keeps one call in flight", async () => {
    const { queue, sent, settle } = held();
    queue.tell({ t: "move", x: 0.1, y: 0.1 });
    queue.tell({ t: "move", x: 0.2, y: 0.2 });
    queue.tell({ t: "move", x: 0.3, y: 0.3 });
    expect(sent).toEqual([[{ t: "move", x: 0.1, y: 0.1 }]]);
    await settle();
    expect(sent[1]).toEqual([{ t: "move", x: 0.3, y: 0.3 }]);
  });

  it("never moves a click before or after its place", async () => {
    const { queue, sent, settle } = held();
    queue.tell({ t: "refresh" });
    queue.tell({ t: "move", x: 0.1, y: 0.1 });
    queue.tell({ t: "button", x: 0.1, y: 0.1, button: 0, down: true });
    queue.tell({ t: "move", x: 0.2, y: 0.2 });
    queue.tell({ t: "move", x: 0.3, y: 0.3 });
    queue.tell({ t: "button", x: 0.3, y: 0.3, button: 0, down: false });
    await settle();
    expect(sent[1].map((m) => m.t)).toEqual(["move", "button", "move", "button"]);
    expect(sent[1][2]).toEqual({ t: "move", x: 0.3, y: 0.3 });
  });

  it("adds wheels up, joins typing and keeps only the newest ack", async () => {
    const { queue, sent, settle } = held();
    queue.tell({ t: "refresh" });
    queue.tell({ t: "ack", seq: 1 });
    queue.tell({ t: "wheel", dx: 0, dy: 10 });
    queue.tell({ t: "wheel", dx: 1, dy: 5 });
    queue.tell({ t: "ack", seq: 2 });
    queue.tell({ t: "text", text: "a" });
    queue.tell({ t: "text", text: "ç" });
    await settle();
    expect(sent[1]).toEqual([
      { t: "ack", seq: 2 },
      { t: "wheel", dx: 1, dy: 15 },
      { t: "text", text: "aç" },
    ]);
  });

  it("goes on after a failed call and stops after closing", async () => {
    let calls = 0;
    const queue = new InputQueue(async () => {
      calls += 1;
      throw new Error("gone");
    });
    queue.tell({ t: "refresh" });
    await new Promise((r) => setTimeout(r));
    queue.tell({ t: "refresh" });
    await new Promise((r) => setTimeout(r));
    expect(calls).toBe(2);
    queue.close();
    queue.tell({ t: "refresh" });
    expect(calls).toBe(2);
  });
});
