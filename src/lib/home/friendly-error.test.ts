import { describe, expect, it } from "vitest";
import { browserMayHelp, classifyError } from "./friendly-error";

describe("classifyError", () => {
  it("treats an Instagram login redirect as a login problem", () => {
    expect(classifyError("Instagram redirected to login; the post may not be public")).toBe("login");
  });
});

describe("classifyError for local problems", () => {
  it("says a protected folder is a folder problem", () => {
    expect(classifyError("yt-dlp: ERROR: unable to open for writing: [Errno 13] Permission denied: '/Volumes/Disk/Clip.mp4.part'")).toBe("folder");
    expect(classifyError("OmniGet is not allowed to write in this folder. Choose another download folder or change its permissions.")).toBe("folder");
  });
  it("does not blame the folder when the engine itself did not open", () => {
    expect(classifyError("Failed to start yt-dlp: Permission denied (os error 13)")).not.toBe("folder");
  });
  it("does not blame the network when the engine was only slow", () => {
    expect(classifyError("yt-dlp unavailable: yt-dlp --version timed out")).toBe("slow");
  });
});

describe("classifyError for FFmpeg and refused access", () => {
  it("does not say the video was saved when FFmpeg is missing", () => {
    expect(classifyError("FFmpeg is required for this download. Install it from Settings. (FFmpeg not found. Install FFmpeg to download this format.)")).toBe("ffmpeg_missing");
    expect(classifyError("ERROR: Postprocessing: Conversion failed!")).toBe("ffmpeg");
  });
  it("does not call every refused access a request to slow down", () => {
    const denied = "Access was denied. A 403 alone does not identify whether authentication, rate limits, an expired URL or another restriction caused it.";
    expect(classifyError(denied)).not.toBe("rate");
    expect(classifyError("HTTP Error 403: rate limit exceeded")).toBe("rate");
  });
});

describe("browserMayHelp", () => {
  it("offers the embedded browser when the extractor fails on the site", () => {
    expect(browserMayHelp(classifyError("ERROR: Unable to extract video data; HTTP Error 403: Forbidden"))).toBe(true);
    expect(browserMayHelp("unsupported")).toBe(true);
    expect(browserMayHelp("login")).toBe(true);
  });
  it("does not offer it for problems the browser cannot fix", () => {
    expect(browserMayHelp("network")).toBe(false);
    expect(browserMayHelp("ffmpeg")).toBe(false);
    expect(browserMayHelp("removed")).toBe(false);
  });
});
