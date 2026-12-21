import { describe, expect, it } from "vitest";
import { applyRuleToDownloadOptions, shouldMergeAudio, selectDownloadQuality } from "./download-rule-options";

describe("Home quality choices", () => {
  it("uses audio mode without replacing the saved video resolution", () => {
    expect(selectDownloadQuality("mute", "1080p", "audio")).toEqual({ mode: "audio", quality: "1080p" });
    expect(selectDownloadQuality("auto", "best", "audio")).toEqual({ mode: "audio", quality: "best" });
  });

  it("leaves audio mode when choosing video but keeps a deliberate mute", () => {
    expect(selectDownloadQuality("audio", "1080p", "720p")).toEqual({ mode: "auto", quality: "720p" });
    expect(selectDownloadQuality("mute", "480p", "best")).toEqual({ mode: "mute", quality: "best" });
  });

  it("prevents an audio-only rule from overriding an explicit return to video", () => {
    const choice = {
      ...selectDownloadQuality("audio", "1080p", "720p"),
      modeExplicit: true, formatId: null, outputDir: "", outputDirExplicit: false,
    };
    expect(applyRuleToDownloadOptions(choice, { audio_only: true }).downloadMode).toBe("auto");
    expect(applyRuleToDownloadOptions({ ...choice, modeExplicit: false }, { audio_only: true }).downloadMode).toBe("audio");
    expect(applyRuleToDownloadOptions(choice, null).downloadMode).toBeNull();
  });
});

describe("manual video formats", () => {
  const video = { format_id: "137", has_video: true, has_audio: false };
  const audio = { format_id: "140", has_video: false, has_audio: true };
  const muxed = { format_id: "18", has_video: true, has_audio: true };
  const formats = [video, audio, muxed];

  it("keeps sound in Auto when the only audio is in a combined format", () => {
    expect(shouldMergeAudio([video, muxed], "137", "auto")).toBe(true);
    expect(shouldMergeAudio([muxed, video], "137", "auto")).toBe(true);
    expect(shouldMergeAudio([video], "137", "auto")).toBe(false);
  });

  it("requests audio for a video-only selection and leaves complete formats and selectors alone", () => {
    expect(shouldMergeAudio([video, audio], "137", "auto")).toBe(true);
    expect(shouldMergeAudio(formats, "137", "auto")).toBe(true);
    for (const id of [null, "unknown", "140", "18", "137+140", "137+ba/b"]) {
      expect(shouldMergeAudio(formats, id, "auto")).toBe(false);
    }
  });

  it("does not add tracks to mute or audio-only downloads", () => {
    for (const available of [formats, [video, muxed]]) {
      expect(shouldMergeAudio(available, "137", "mute")).toBe(false);
      expect(shouldMergeAudio(available, "137", "audio")).toBe(false);
    }
  });
});
