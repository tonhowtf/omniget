import { describe, expect, it } from "vitest";
import { classifyError } from "./friendly-error";
import { guideSite } from "./login-guide";

describe("login guide", () => {
  it("knows the site of the link, with or without the scheme", () => {
    expect(guideSite("https://www.instagram.com/reel/abc/")).toBe("instagram");
    expect(guideSite("https://youtu.be/abc")).toBe("youtube");
    expect(guideSite("music.youtube.com/watch?v=abc")).toBe("youtube");
    expect(guideSite("https://vm.tiktok.com/abc")).toBe("tiktok");
  });

  it("does not guide other sites or a lookalike address", () => {
    for (const url of ["https://vimeo.com/1", "https://notinstagram.com/", "https://tiktok.com.evil.test/", "", undefined]) {
      expect(guideSite(url)).toBeNull();
    }
  });

  it("covers what each site answers when a login is missing", () => {
    for (const message of [
      "Instagram redirected to login; the post may not be public",
      "Sign in to confirm you're not a bot. Use --cookies-from-browser",
      "TikTok: This post may not be comfortable for some audiences. Log in for access. Use --cookies",
    ]) {
      expect(classifyError(message)).toBe("login");
    }
  });
});
