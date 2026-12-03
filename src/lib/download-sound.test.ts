import { afterEach, describe, expect, it, vi } from "vitest";
import {
  isDownloadSoundEnabled,
  playDownloadCompleteSound,
  setDownloadSoundEnabled,
} from "./download-sound";

function createFakeStorage() {
  const map = new Map<string, string>();
  return {
    getItem: (k: string) => map.get(k) ?? null,
    setItem: (k: string, v: string) => {
      map.set(k, v);
    },
    removeItem: (k: string) => {
      map.delete(k);
    },
  };
}

describe("download-sound", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("defaults to enabled and persists toggle", () => {
    vi.stubGlobal("localStorage", createFakeStorage());
    expect(isDownloadSoundEnabled()).toBe(true);
    setDownloadSoundEnabled(false);
    expect(isDownloadSoundEnabled()).toBe(false);
    setDownloadSoundEnabled(true);
    expect(isDownloadSoundEnabled()).toBe(true);
  });

  it("skips audio playback when disabled", () => {
    vi.stubGlobal("localStorage", createFakeStorage());
    setDownloadSoundEnabled(false);
    expect(playDownloadCompleteSound()).toBe(false);
  });
});
