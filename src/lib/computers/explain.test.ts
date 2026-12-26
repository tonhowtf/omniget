import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async () => ({ "remote access is paused": "paused", "links are not copied": "links_stay" })),
}));
vi.mock("$lib/i18n", async () => {
  const { readable } = await import("svelte/store");
  return { t: readable((key: string) => `<${key}>`) };
});

const { explain, learn, say } = await import("./explain");

beforeEach(() => learn());

describe("what went wrong, in the person's language", () => {
  it("prefers the sentence of the engine", () => {
    expect(explain({ code: "LINK_REFUSED", key: "paused", message: "remote access is paused" })).toBe(
      "<computers.says.paused>",
    );
    expect(say("LINK_REFUSED: remote access is paused")).toBe("<computers.says.paused>");
  });

  it("explains the kind of problem when there is no sentence", () => {
    expect(explain({ code: "LINK_UNREACHABLE", key: null, message: "connection refused (os error 61)" })).toBe(
      "<computers.fault.unreachable>",
    );
    expect(say("LINK_CLOSED: the other computer closed the connection")).toBe("<computers.fault.closed>");
  });

  it("translates the reason and keeps the file it is about", () => {
    expect(say("docs/a: b: links are not copied")).toBe("docs/a: b: <computers.says.links_stay>");
    expect(say("docs/a: Permission denied (os error 13)")).toBe("docs/a: Permission denied (os error 13)");
  });

  it("shows the words of the system when nobody translated them", () => {
    expect(explain({ code: "LINK_IO", key: null, message: "No space left on device" })).toBe("No space left on device");
    expect(say("permission denied")).toBe("permission denied");
    expect(say(null)).toBe("");
  });
});
