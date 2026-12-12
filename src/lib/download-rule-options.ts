type DownloadMode = "auto" | "audio" | "mute";

export type RuleThen = {
  output_dir?: string | null;
  quality?: string | null;
  audio_only?: boolean | null;
};

type HomeDownloadChoice = {
  outputDir: string;
  outputDirExplicit: boolean;
  mode: DownloadMode;
  modeExplicit: boolean;
  quality: string;
  formatId: string | null;
};

type RuleOptions = {
  outputDir: string;
  mode: DownloadMode;
  quality: string;
  downloadMode: DownloadMode | null;
  applied: { outputDir: boolean; mode: boolean; quality: boolean };
};

export function selectDownloadQuality(mode: DownloadMode, quality: string, choice: string): { mode: DownloadMode; quality: string } {
  if (choice === "audio") return { mode: "audio", quality };
  return { mode: mode === "audio" ? "auto" : mode, quality: choice };
}

type MediaFormat = { format_id: string; has_video: boolean; has_audio: boolean };

export function shouldMergeAudio(formats: MediaFormat[], id: string | null, mode: DownloadMode): boolean {
  if (mode !== "auto" || !id || !/^[\w.-]+$/.test(id)) return false;
  const selected = formats.find(f => f.format_id === id);
  return !!selected?.has_video && !selected.has_audio && formats.some(f => f.has_audio && !f.has_video);
}

export function applyRuleToDownloadOptions(choice: HomeDownloadChoice, rule: RuleThen | null | undefined): RuleOptions {
  let { outputDir, mode, quality } = choice;
  const applied = { outputDir: false, mode: false, quality: false };

  if (rule) {
    if (rule.output_dir && !choice.outputDirExplicit) {
      outputDir = rule.output_dir;
      applied.outputDir = true;
    }
    if (rule.quality && !choice.quality) {
      quality = rule.quality;
      applied.quality = true;
    }
    if (rule.audio_only === true && !choice.modeExplicit && choice.formatId === null && mode !== "audio") {
      mode = "audio";
      applied.mode = true;
    }
  }

  // The queue applies audio-only rules again when the mode is null.
  const downloadMode = mode === "auto" && !rule?.audio_only ? null : mode;
  return { outputDir, mode, quality, downloadMode, applied };
}
