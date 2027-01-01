import { readFileSync } from "node:fs";
import { afterEach, describe, expect, it, vi } from "vitest";
import { translateBackendError } from "./error-translate";
import { browserMayHelp, classifyError } from "./home/friendly-error";

const t = (key: string) => key;
const withValues = (key: string, vars: Record<string, string | number>) => `${key}:${JSON.stringify(vars)}`;

describe("a tool blocked by Windows", () => {
  it.each([
    ["Failed to start yt-dlp: blocked (os error 4551)", "windows_ytdlp_blocked"],
    ["Failed to run ffmpeg: blocked (os error 4551)", "windows_ffmpeg_blocked"],
  ])("explains %s", (message, key) => {
    expect(translateBackendError(message, t)).toBe(`settings.dependencies.${key}`);
    expect(translateBackendError(message, t, withValues)).toContain("pick_file");
  });
});

describe("isolated download errors", () => {
  const code = "WORKER_DEPENDENCY_FILES_UNAVAILABLE";
  afterEach(() => vi.unstubAllGlobals());

  it.each(["Win32", "Linux x86_64"])("explains the platform limit on %s", (platform) => {
    vi.stubGlobal("navigator", { platform });
    expect(classifyError(code)).toBe("worker_platform");
    expect(browserMayHelp(classifyError(code))).toBe(false);
    expect(translateBackendError(`[omniget] failed fetching video info after 1.2s: ${code}`, t))
      .toContain("omnibox.err.worker_platform.body");
  });

  it("points Mac users to the local dependencies without blaming the site", () => {
    vi.stubGlobal("navigator", { platform: "MacIntel" });
    expect(classifyError(code)).toBe("worker_files");
    expect(browserMayHelp(classifyError(code))).toBe(false);
    expect(translateBackendError(`Failed to get formats: ${code}`, t)).toContain("omnibox.err.worker_files.body");
  });

  it.each(["zh", "zh-TW"])("gives actionable local guidance in %s", (locale) => {
    const messages = JSON.parse(readFileSync(new URL(`./i18n/${locale}.json`, import.meta.url), "utf8"));
    const translate = (key: string) => key.split(".").reduce((value, part) => value?.[part], messages) ?? key;
    for (const platform of ["Win32", "MacIntel"]) {
      vi.stubGlobal("navigator", { platform });
      const text = translateBackendError(`[omniget] download failed: ${code}`, translate);
      expect(text).toContain(messages.nav.home);
      expect(text).toContain(platform === "Win32" ? "macOS" : messages.nav.settings);
      expect(text).not.toMatch(/WORKER_|download failed|omnibox\./);
    }
  });

  it("preserves unknown worker codes for diagnosis", () => {
    const other = `${code}_OTHER`;
    expect(classifyError(other)).toBe("generic");
    expect(translateBackendError(other, t)).toBe(other);
  });

  it("explains an unavailable isolation preflight without suggesting broken dependencies on Mac", () => {
    const preflight = "EXECUTION_ISOLATION_REQUIRED";
    vi.stubGlobal("navigator", { platform: "Win32" });
    expect(classifyError(preflight)).toBe("worker_platform");
    vi.stubGlobal("navigator", { platform: "MacIntel" });
    expect(classifyError(preflight)).toBe("worker_missing");
    expect(translateBackendError(preflight, t)).toContain("omnibox.err.worker_missing.body");
    expect(browserMayHelp(classifyError(preflight))).toBe(false);
  });
});

describe("translateBackendError", () => {
  it("keeps current and historical missing downloads on the same recovery message", () => {
    const english = JSON.parse(readFileSync(new URL("./i18n/en.json", import.meta.url), "utf8"));
    const legacy = "Download reported success but the file is missing or empty. Check disk space and antivirus exclusions, then retry.";
    const current = "The downloaded file is missing or empty. Check free disk space and your antivirus history. Keep protection on and leave blocked files in quarantine.";
    for (const error of [legacy, current]) {
      expect(translateBackendError(error, t)).toBe("errors.output_missing");
    }
    expect(english.errors.output_missing).toContain("antivirus history");
    expect(english.errors.output_missing).not.toMatch(/exclusion|retry|try again/i);
  });

  it("names the failing step and what to change", () => {
    const out = translateBackendError(
      "Post-processing failed at the merge step (open_input): Error opening input files: Result too large",
      t,
      withValues,
    );
    expect(out).toContain("errors.postprocess_step:");
    expect(out).toContain("errors.postprocess_step_name.merge");
    expect(out).toContain("errors.postprocess_advice.open_input");
    expect(out).toContain("Result too large");
  });

  it("finds the step message inside the wider queue error", () => {
    expect(
      translateBackendError("x (Post-processing failed at the embed_thumbnail step (generic): boom)", t),
    ).toContain("errors.postprocess_step_name.embed_thumbnail");
  });

  it("reports the line of an invalid archive file", () => {
    expect(translateBackendError("ArchiveInvalidLine|4|hello there you", t, withValues)).toContain('"line":"4"');
  });

  it("translates the Facebook login message", () => {
    expect(
      translateBackendError(
        "Facebook did not show this post without a login. Import cookies for this site in Settings → Cookies, then retry.",
        t,
      ),
    ).toBe("errors.facebook_login");
  });
});

describe("connection and folder causes", () => {
  const key = (k: string) => k;
  const sent = (cause: string) => translateBackendError(`error sending request for url (https://proxy.example.com/refused.mp4): client error (Connect): ${cause}`, key);

  it("says why the connection failed", () => {
    expect(sent("dns error: failed to lookup address information")).toBe("errors.conn_dns");
    expect(sent("tcp connect error: Connection refused (os error 61)")).toBe("errors.conn_refused");
    expect(sent("invalid peer certificate: UnknownIssuer")).toBe("errors.conn_certificate");
    expect(sent("proxy authentication required")).toBe("errors.conn_proxy");
  });

  it("names the folder that refused the file", () => {
    const raw = 'Cannot write to "C:\\Program Files\\Course": Access is denied. (os error 5). Choose another folder.';
    expect(translateBackendError(raw, key, (k, v) => `${k} ${v.path}`)).toBe("errors.folder_refused C:\\Program Files\\Course");
  });
});

describe("classifyError", () => {
  it("treats login wording from Facebook and Instagram as a login problem", () => {
    expect(classifyError("You must be logged in to view this")).toBe("login");
    expect(classifyError("This video is only available for registered users")).toBe("login");
    expect(classifyError("Facebook did not show this post without a login.")).toBe("login");
  });

  it("answers at once for a long unbalanced post-processing detail", () => {
    const msg = `Post-processing failed at the merge step (generic): ${"(".repeat(40000)}`;
    const started = performance.now();
    translateBackendError(msg, (k) => k);
    expect(performance.now() - started).toBeLessThan(1000);
  });

  it("names ffprobe when only that program is missing", () => {
    const only = "ffprobe not found. FFmpeg is made of two programs and this one is missing. Install both in Settings.";
    const wrapped = `FFmpeg is required for this download. Install it from Settings. (${only})`;
    expect(translateBackendError(only, t)).toBe("errors.ffprobe_missing");
    expect(translateBackendError(wrapped, t)).toBe("errors.ffprobe_missing");
  });
});
