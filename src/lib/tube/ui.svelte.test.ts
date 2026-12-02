import { describe, expect, it, vi } from "vitest";

vi.stubGlobal("$state", <T>(value: T) => value);
const { routeFromYoutubeUrl } = await import("./ui.svelte");

describe("routeFromYoutubeUrl", () => {
  it("opens a watch link on youtube.com and its subdomains", () => {
    expect(routeFromYoutubeUrl("https://www.youtube.com/watch?v=abcdefghijk")?.name).toBe("watch");
    expect(routeFromYoutubeUrl("https://music.youtube.com/watch?v=abcdefghijk")?.name).toBe("watch");
  });

  it("rejects a host that only ends with youtube.com", () => {
    expect(routeFromYoutubeUrl("https://notyoutube.com/watch?v=abcdefghijk")).toBeNull();
  });
});
