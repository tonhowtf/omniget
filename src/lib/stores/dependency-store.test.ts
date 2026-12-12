import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const ytdlp = { name: "yt-dlp", installed: true };
const ffmpeg = { name: "FFmpeg", installed: true };
let store: typeof import("./dependency-store.svelte");

beforeEach(async () => {
  vi.resetModules();
  invoke.mockReset();
  vi.stubGlobal("$state", <T>(value: T) => value);
  store = await import("./dependency-store.svelte");
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("download engine banner", () => {
  it("keeps the install action when only FFmpeg is missing", async () => {
    invoke.mockResolvedValueOnce([ytdlp, { ...ffmpeg, installed: false }]);
    await store.refreshEngineStatus();
    expect(invoke).toHaveBeenCalledWith("check_dependencies");
    expect(store.getMissingEngineTools()).toEqual(["FFmpeg"]);

    invoke.mockResolvedValueOnce([{ ...ytdlp, installed: false }, ffmpeg]);
    await store.refreshEngineStatus();
    expect(store.getMissingEngineTools()).toEqual(["yt-dlp"]);

    invoke.mockResolvedValueOnce([ytdlp, ffmpeg]);
    await store.refreshEngineStatus();
    expect(store.getMissingEngineTools()).toEqual([]);
  });

  it("ignores a stale startup check after a successful installation", async () => {
    let resolveStartup!: (rows: unknown) => void;
    const startup = new Promise((resolve) => { resolveStartup = resolve; });
    invoke.mockReturnValueOnce(startup).mockResolvedValueOnce([ytdlp, ffmpeg]);
    const pending = store.refreshEngineStatus();
    await store.refreshEngineStatus();
    resolveStartup([ytdlp, { ...ffmpeg, installed: false }]);
    await pending;
    expect(store.getMissingEngineTools()).toEqual([]);
  });

  it("keeps the last confirmed state if the check fails or returns incomplete data", async () => {
    invoke.mockRejectedValueOnce(new Error("check failed"));
    expect(await store.refreshEngineStatus()).toBeNull();
    expect(store.getMissingEngineTools()).toEqual([]);

    invoke.mockResolvedValueOnce([ytdlp, { ...ffmpeg, installed: false }]).mockResolvedValueOnce([ytdlp]);
    await store.refreshEngineStatus();
    expect(await store.refreshEngineStatus()).toBeNull();
    expect(store.getMissingEngineTools()).toEqual(["FFmpeg"]);
  });
});
