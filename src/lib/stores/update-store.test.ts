import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const native = vi.hoisted(() => ({
  check: vi.fn(),
  invoke: vi.fn(),
  relaunch: vi.fn(),
  downloadAndInstall: vi.fn(),
  close: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({ invoke: native.invoke }));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: vi.fn() }));
vi.mock("@tauri-apps/plugin-updater", () => ({ check: native.check }));
vi.mock("@tauri-apps/plugin-process", () => ({ relaunch: native.relaunch }));

const page = "https://getomniget.com/download/macos";
const install = { kind: "app", self_update: true, download_url: page };
const release = {
  version: "2.0.0",
  body: "Release notes",
  downloadAndInstall: native.downloadAndInstall,
  close: native.close,
};
const pending = "omniget_pending_changelog";
let storage: Map<string, string>;
let store: typeof import("./update-store.svelte");

beforeEach(async () => {
  vi.resetModules();
  vi.resetAllMocks();
  storage = new Map();
  vi.stubGlobal("$state", <T>(value: T) => value);
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => storage.set(key, value),
    removeItem: (key: string) => storage.delete(key),
  });
  native.invoke.mockImplementation(async (command: string) => command === "get_install_info" ? install : null);
  native.check.mockResolvedValue(release);
  native.close.mockResolvedValue(undefined);
  store = await import("./update-store.svelte");
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("verified app updates", () => {
  it.each([
    "The signature verification failed",
    "The signature was created with a different key than the one provided",
    "Invalid encoding in minisign data",
    "The update was signed for version 1.0 but the update endpoint announced version 2.0.",
    "The update signature does not specify the version it was signed for",
    "Invalid symbol 33, offset 1.",
  ])("blocks automatic installation after %s", async (message) => {
    storage.set(pending, "previous notes");
    await store.refreshUpdateInfo();
    native.downloadAndInstall.mockRejectedValueOnce(message);
    await store.installAvailableUpdate();
    expect(store.getUpdateInfo()).toMatchObject({
      signatureBlocked: true,
      selfUpdate: false,
      downloadUrl: page,
    });
    await store.installAvailableUpdate();
    expect(native.downloadAndInstall).toHaveBeenCalledOnce();
    expect(native.relaunch).not.toHaveBeenCalled();
    expect(storage.get(pending)).toBe("previous notes");
    expect(native.close).toHaveBeenCalledTimes(2);
  });

  it("keeps a manual route when the signature is missing at startup", async () => {
    native.check.mockRejectedValueOnce(new Error("the `signature` field was not set on the updater response"));
    await store.refreshUpdateInfo();
    expect(store.getUpdateInfo()).toMatchObject({
      signatureBlocked: true, available: false, selfUpdate: false, downloadUrl: page,
    });
    await store.installAvailableUpdate();
    expect(native.downloadAndInstall).not.toHaveBeenCalled();
    expect(native.relaunch).not.toHaveBeenCalled();
  });

  it("ignores a late successful check after blocking an invalid update", async () => {
    let complete!: (result: typeof release) => void;
    native.check.mockReturnValueOnce(new Promise<typeof release>((resolve) => { complete = resolve; }));
    native.check.mockRejectedValueOnce("Invalid signature");
    const late = store.refreshUpdateInfo();
    await store.refreshUpdateInfo();
    complete(release);
    await late;
    expect(store.getUpdateInfo().signatureBlocked).toBe(true);
    await store.refreshUpdateInfo();
    expect(native.check).toHaveBeenCalledTimes(2);
  });

  it("waits for native validation after the last download event", async () => {
    await store.refreshUpdateInfo();
    native.downloadAndInstall.mockImplementationOnce(async (emit) => {
      emit({ event: "Started", data: { contentLength: 100 } });
      emit({ event: "Progress", data: { chunkLength: 100 } });
      expect(store.getUpdateInfo().progress).toBe(99);
      emit({ event: "Finished" });
      expect(store.getUpdateInfo()).toMatchObject({ updating: true, progress: 100 });
      expect(native.relaunch).not.toHaveBeenCalled();
      throw new Error("The signature verification failed");
    });
    await store.installAvailableUpdate();
    expect(store.getUpdateInfo().signatureBlocked).toBe(true);
    expect(native.relaunch).not.toHaveBeenCalled();
  });

  it("preserves the signature failure when changelog cleanup is unavailable", async () => {
    await store.refreshUpdateInfo();
    native.downloadAndInstall.mockImplementationOnce(async () => {
      vi.stubGlobal("localStorage", { getItem: () => { throw new Error("Storage unavailable"); } });
      throw new Error("The signature verification failed");
    });
    await store.installAvailableUpdate();
    expect(store.getUpdateInfo().signatureBlocked).toBe(true);
    expect(native.relaunch).not.toHaveBeenCalled();
  });

  it("only offers an official download page on a failed second check", async () => {
    native.invoke.mockResolvedValueOnce({ ...install, download_url: "https://example.org/download" });
    await store.refreshUpdateInfo();
    native.check.mockRejectedValueOnce("Invalid signature");
    await store.installAvailableUpdate();
    expect(store.getUpdateInfo()).toMatchObject({
      signatureBlocked: true, downloadUrl: "https://getomniget.com/download",
    });
    expect(storage.has(pending)).toBe(false);
    expect(native.downloadAndInstall).not.toHaveBeenCalled();
  });

  it("lets a temporary failure retry and relaunches only after a successful installation", async () => {
    await store.refreshUpdateInfo();
    native.downloadAndInstall.mockRejectedValueOnce(new Error("Network timeout"));
    await expect(store.installAvailableUpdate()).rejects.toThrow("Network timeout");
    expect(store.getUpdateInfo().signatureBlocked).toBeFalsy();
    expect(storage.has(pending)).toBe(false);
    expect(native.relaunch).not.toHaveBeenCalled();
    await Promise.all([store.installAvailableUpdate(), store.installAvailableUpdate()]);
    expect(native.downloadAndInstall).toHaveBeenCalledTimes(2);
    expect(native.relaunch).toHaveBeenCalledOnce();
    expect(storage.get(pending)).toBe(JSON.stringify({ body: release.body, version: release.version }));
  });

  it("keeps a portable installation on the manual update path", async () => {
    native.invoke.mockResolvedValueOnce({ ...install, self_update: false });
    await store.refreshUpdateInfo();
    await store.installAvailableUpdate();
    expect(store.getUpdateInfo().signatureBlocked).toBeFalsy();
    expect(native.downloadAndInstall).not.toHaveBeenCalled();
  });

  it("offers the download page until installer support can be confirmed", async () => {
    native.invoke.mockRejectedValueOnce(new Error("Install detection unavailable"));
    await store.refreshUpdateInfo();
    expect(store.getUpdateInfo()).toMatchObject({
      available: true, selfUpdate: false, downloadUrl: "https://getomniget.com/download",
    });
    await store.installAvailableUpdate();
    expect(native.downloadAndInstall).not.toHaveBeenCalled();
    native.invoke.mockResolvedValueOnce({
      kind: "installer", self_update: true, download_url: "https://getomniget.com/download/windows",
    });
    await store.refreshUpdateInfo();
    expect(store.getUpdateInfo()).toMatchObject({ installKind: "installer", selfUpdate: true });
  });

  it("does not run the installer if the second check cannot confirm support", async () => {
    await store.refreshUpdateInfo();
    native.invoke.mockRejectedValueOnce(new Error("Install detection unavailable"));
    await store.installAvailableUpdate();
    expect(store.getUpdateInfo()).toMatchObject({
      available: true, installKind: "unknown", selfUpdate: false, updating: false, downloadUrl: page,
    });
    expect(native.downloadAndInstall).not.toHaveBeenCalled();
    expect(native.relaunch).not.toHaveBeenCalled();
  });

  it("never replaces a managed MSI with the fallback Windows setup program", async () => {
    const windows = "https://getomniget.com/download/windows";
    const msi = { kind: "msi", self_update: true, download_url: windows };
    native.invoke.mockImplementation(async (command: string) => command === "get_install_info" ? msi : null);
    const platforms = {
      "windows-x86_64": { url: "https://getomniget.com/dl/v2.0.0/setup.exe", signature: "setup" },
    };
    native.check.mockResolvedValue({ ...release, rawJson: { platforms } });
    await store.refreshUpdateInfo();
    expect(store.getUpdateInfo()).toMatchObject({ available: true, selfUpdate: false, downloadUrl: windows });
    const target = { url: "https://getomniget.com/dl/v2.0.0/omniget_2.0.0_x64_en-US.msi", signature: "msi" };
    native.check.mockResolvedValueOnce({
      ...release, rawJson: { platforms: { ...platforms, "windows-x86_64-msi": target } },
    });
    await store.refreshUpdateInfo();
    expect(store.getUpdateInfo().selfUpdate).toBe(true);
    await store.installAvailableUpdate();
    expect(store.getUpdateInfo().selfUpdate).toBe(false);
    expect(native.downloadAndInstall).not.toHaveBeenCalled();
    expect(native.relaunch).not.toHaveBeenCalled();
  });

  it("respects the Windows portable result from a second detection", async () => {
    const windows = "https://getomniget.com/download/windows";
    native.invoke.mockResolvedValueOnce({ kind: "installer", self_update: true, download_url: windows });
    await store.refreshUpdateInfo();
    native.invoke.mockResolvedValueOnce({ kind: "portable", self_update: false, download_url: windows });
    await store.installAvailableUpdate();
    expect(store.getUpdateInfo()).toMatchObject({
      available: true, installKind: "portable", selfUpdate: false, downloadUrl: windows,
    });
    expect(native.downloadAndInstall).not.toHaveBeenCalled();
    expect(native.relaunch).not.toHaveBeenCalled();
  });
});
