import { beforeEach, describe as group, expect, it, vi } from "vitest";
import type { Working } from "./types";

vi.stubGlobal("$state", Object.assign(<T>(value: T) => value, { raw: <T>(value: T) => value }));
vi.mock("$lib/i18n", async () => {
  const { readable } = await import("svelte/store");
  return { t: readable((key: string) => key) };
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => ({}) }));

let hear: (event: Working) => void = () => {};
let finish: () => void = () => {};
let fail: (e: unknown) => void = () => {};
const answered = vi.fn(async () => {});
vi.mock("./api", () => ({
  askHelper: (_pin: string, _helper: string, _text: string, _careful: boolean, heard: typeof hear) =>
    new Promise<void>((done, failed) => {
      hear = heard;
      finish = done;
      fail = failed;
    }),
  answerHelper: answered,
  stopHelper: async () => {},
  forgetHelper: async () => {},
}));

const { describe, HelperTalk, wanted } = await import("./helper.svelte");

group("the AI on the other computer", () => {
  beforeEach(() => answered.mockClear());

  it("joins the text and shows how each step ended", async () => {
    const talk = new HelperTalk("pin", "PC");
    const done = talk.ask("codex", " open the notes ", false);
    expect(talk.busy).toBe(true);
    hear({ t: "text", text: "Opening" });
    hear({ t: "text", text: " it" });
    hear({ t: "step", id: "1", tool: "computer_run", input: { command: "notepad" } });
    hear({ t: "step", id: "2", tool: "computer_look", input: { what: "picture" } });
    expect(talk.entries).toMatchObject([{}, {}, { state: "running" }, { state: "running" }]);
    hear({ t: "done", id: "1", ok: true, output: "opened" });
    hear({ t: "done", id: "2", ok: false, output: "no screen" });
    hear({ t: "step", id: "3", tool: "WebSearch", input: {} });
    finish();
    await done;
    expect(talk.busy).toBe(false);
    expect(talk.entries).toMatchObject([
      { kind: "mine", text: "open the notes" },
      { kind: "said", text: "Opening it" },
      { kind: "step", state: "done", output: "opened" },
      { kind: "step", state: "failed", output: "no screen" },
      { kind: "step", state: "done", output: "" },
    ]);
  });

  it.each(["stopped", "broken"])("leaves no question or step hanging when it is %s", async (how) => {
    const talk = new HelperTalk("pin", "PC");
    const done = talk.ask("codex", "clean up", true);
    hear({ t: "step", id: "1", tool: "computer_run", input: {} });
    hear({ t: "ask", id: "1", tool: "computer_run", preview: "{}" });
    if (how === "stopped") {
      talk.stop();
      finish();
    } else {
      fail({ code: "LINK_IO", key: null, message: "gone" });
    }
    await done;
    expect(talk.entries.slice(1, 3)).toMatchObject([{ state: "stopped" }, { kind: "ask", open: false }]);
  });

  it("asks once and shows why a request failed", async () => {
    const talk = new HelperTalk("pin", "PC");
    const done = talk.ask("codex", "delete it", true);
    hear({ t: "ask", id: "7", tool: "computer_run", preview: "del a.txt" });
    await talk.answer("7", false);
    expect(answered).toHaveBeenCalledWith("pin", "7", false);
    expect(talk.entries.at(-1)).toMatchObject({ kind: "ask", open: false });
    fail({ code: "LINK_IO", key: null, message: "no key" });
    await done;
    expect(talk.entries.at(-1)).toEqual({ kind: "error", text: "no key" });
  });

  it("says in a few words what each step did", () => {
    expect(describe("computer_run", { command: "npm test" }, "PC")).toEqual({
      key: "computers.ai.ran",
      values: { name: "PC" },
      detail: "npm test",
    });
    const acted = describe(
      "computer_act",
      {
        steps: [
          { action: "double_click", ref: "@s1:e2" },
          { action: "type", text: "hi" },
          { action: "press", key: "s", modifiers: ["ctrl"] },
        ],
      },
      "PC",
    );
    expect(acted.detail).toBe('double click · type "hi" · press ctrl+s');
    expect(describe("computer_copy", { to: "there", paths: ["/a", "/b"] }, "PC").key).toBe("computers.ai.copied_there");
    expect(describe("WebSearch", {}, "PC")).toEqual({
      key: "computers.ai.used",
      values: { name: "PC", tool: "WebSearch" },
      detail: "",
    });
  });

  it("shows all of what is being asked before anyone allows it", () => {
    const paths = Array.from({ length: 100 }, (_, i) => `/Users/me/${"x".repeat(60)}/${i}`);
    const copy = wanted("computer_copy", JSON.stringify({ to: "there", paths, folder: "C:\\in" }), "PC");
    expect(copy).toMatchObject({ key: "computers.ai.want_copy_there", values: { name: "PC", count: 100 } });
    expect(copy?.detail.split("\n")).toEqual([...paths, "→ C:\\in"]);
    expect(wanted("computer_files", '{"op":"write","path":"a.txt","content":"hi"}', "PC")).toEqual({
      key: "computers.ai.want_write",
      values: { name: "PC" },
      detail: "a.txt\nhi",
    });
    expect(wanted("computer_sync", "{}", "PC")?.key).toBe("computers.ai.want_projects");
    expect(wanted("computer_run", '{"command":"cut off', "PC")).toBeNull();
    expect(wanted("cli:WebFetch", "{}", "PC")).toBeNull();
  });
});
