import { describe, expect, it } from "vitest";
import { cleanLink, linkKey, linksFromPaste, singleLinkInShareText } from "./paste-links";

describe("cleanLink", () => {
  it("drops tracking parameters and keeps the ones that matter", () => {
    expect(cleanLink("https://youtu.be/aqz-KE-bpKQ?si=abc123&t=42")).toBe("https://youtu.be/aqz-KE-bpKQ?t=42");
    expect(cleanLink("https://www.youtube.com/watch?v=aqz-KE-bpKQ&pp=ygU&feature=share")).toBe(
      "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
    );
    expect(cleanLink("https://example.com/video?id=7&utm_source=x&utm_medium=y&fbclid=z")).toBe(
      "https://example.com/video?id=7",
    );
    expect(cleanLink("https://x.com/user/status/1?s=20&t=abc")).toBe("https://x.com/user/status/1");
    expect(cleanLink("https://example.org/page?si=2")).toBe("https://example.org/page?si=2");
  });

  it("unwraps redirect pages", () => {
    const target = "https://video.blender.org/w/dnayqfMS4PAE9pSZ3kyVUb";
    expect(cleanLink(`https://www.youtube.com/redirect?event=video_description&q=${encodeURIComponent(target)}`)).toBe(target);
    expect(cleanLink(`https://l.facebook.com/l.php?u=${encodeURIComponent(target + "?fbclid=1")}&h=x`)).toBe(target);
    expect(cleanLink(`https://www.google.com/url?q=${encodeURIComponent(target)}&sa=D`)).toBe(target);
  });

  it("leaves anything that is not an http link alone", () => {
    expect(cleanLink("magnet:?xt=urn:btih:abc")).toBe("magnet:?xt=urn:btih:abc");
    expect(cleanLink("not a link")).toBe("not a link");
  });
});

describe("linkKey", () => {
  it("gives every shape of the same YouTube video one key", () => {
    const key = linkKey("https://www.youtube.com/watch?v=aqz-KE-bpKQ");
    expect(linkKey("https://youtu.be/aqz-KE-bpKQ")).toBe(key);
    expect(linkKey("https://m.youtube.com/watch?v=aqz-KE-bpKQ")).toBe(key);
    expect(linkKey("https://music.youtube.com/watch?v=aqz-KE-bpKQ")).toBe(key);
    expect(linkKey("https://www.youtube.com/shorts/aqz-KE-bpKQ")).toBe(key);
    expect(linkKey("https://youtu.be/aqz-KE-bpKQ?t=42")).not.toBe(key);
    expect(linkKey("https://www.youtube.com/watch?v=aqz-KE-bpKQ&list=PL1")).not.toBe(key);
  });
});

describe("linksFromPaste", () => {
  it.each([
    "/tmp/Meu arquivo.torrent",
    String.raw`C:\Users\Public\My downloads\Film one.TORRENT`,
    String.raw`\\server\http files\Film one.torrent`,
  ])("keeps the entire local torrent path %s", (path) => {
    expect(linksFromPaste(path)).toEqual([path]);
    expect(singleLinkInShareText(path)).toBeNull();
  });

  it("keeps distinct torrent paths and links in a batch", () => {
    const paths = ["/tmp/Film one.torrent", "/tmp/Film two.torrent", "https://example.org/file.torrent"];
    expect(linksFromPaste(paths.join("\n"))).toEqual(paths);
    expect(linksFromPaste("/tmp/a.torrent /tmp/b.torrent")).toEqual(["/tmp/a.torrent", "/tmp/b.torrent"]);
  });

  it("finds links in prose, lists and commas, cleaned and once each", () => {
    const text = [
      "Watch this: https://youtu.be/aqz-KE-bpKQ?si=zz, and (https://video.blender.org/w/abc).",
      "https://www.youtube.com/watch?v=aqz-KE-bpKQ&feature=share",
      "https://archive.org/details/The_Public_Domain_EP,https://example.com/a?utm_source=x",
    ].join("\n");
    expect(linksFromPaste(text)).toEqual([
      "https://youtu.be/aqz-KE-bpKQ",
      "https://video.blender.org/w/abc",
      "https://archive.org/details/The_Public_Domain_EP",
      "https://example.com/a",
    ]);
  });

  it("keeps magnets, torrent files and p2p codes as they are", () => {
    expect(linksFromPaste("magnet:?xt=urn:btih:abc film.torrent p2p:1234 hello")).toEqual([
      "magnet:?xt=urn:btih:abc",
      "film.torrent",
      "p2p:1234",
    ]);
  });
});

describe("singleLinkInShareText", () => {
  it("finds the link inside text shared from the Douyin app", () => {
    expect(
      singleLinkInShareText("7.43 复制打开抖音，看看【作品】 https://v.douyin.com/iAbCdEf/ Tgb:/ 01/23 z@G.vS")
    ).toBe("https://v.douyin.com/iAbCdEf/");
  });

  it("finds the link after the prefix of the Tencent Video app", () => {
    expect(singleLinkInShareText("【腾讯视频】好看的剧https://m.v.qq.com/x/page/q326831cny0.html，点击观看")).toBe(
      "https://m.v.qq.com/x/page/q326831cny0.html"
    );
  });

  it("leaves a plain link and a plain search alone", () => {
    expect(singleLinkInShareText("https://v.qq.com/x/page/abc.html")).toBeNull();
    expect(singleLinkInShareText("lofi hip hop")).toBeNull();
  });
});
