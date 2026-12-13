import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

import {
  COOKIE_DOMAINS_RESOURCE_PATH,
  DEFAULT_PLATFORM_COOKIE_DOMAINS,
  collectCookiesForTransfer,
  extractCookiesForPlatform,
  getPlatformCookieDomainsCacheSource,
  loadPlatformCookieDomains,
  parseCookieHeader,
  resetPlatformCookieDomainsCacheForTesting,
  topLevelSiteOf,
} from "../src/cookies.js";

function mockGetAllCookies(cookieStore) {
  return async ({ domain }) => cookieStore[domain] ?? [];
}

const FAKE_COOKIES = {
  ".youtube.com": [
    {
      domain: ".youtube.com",
      httpOnly: true,
      path: "/",
      secure: true,
      expirationDate: 1735689600,
      name: "LOGIN_INFO",
      value: "fake-login-info",
    },
    {
      domain: ".youtube.com",
      httpOnly: false,
      path: "/",
      secure: true,
      expirationDate: 1735689600,
      name: "PREF",
      value: "tz=Europe.Paris",
    },
  ],
  ".google.com": [
    {
      domain: ".google.com",
      httpOnly: true,
      path: "/",
      secure: true,
      expirationDate: 1735689600,
      name: "SID",
      value: "fake-sid",
    },
  ],
};

test("extracts cookies for a known platform", async () => {
  const cookies = await extractCookiesForPlatform(
    "youtube",
    mockGetAllCookies(FAKE_COOKIES)
  );

  assert.ok(cookies);
  assert.equal(cookies.length, 3);
  assert.equal(cookies[0].name, "LOGIN_INFO");
  assert.equal(cookies[0].httpOnly, true);
  assert.equal(cookies[2].name, "SID");
  assert.equal(cookies[2].domain, ".google.com");
});

test("converts expirationDate to integer expires field", async () => {
  const cookies = await extractCookiesForPlatform(
    "youtube",
    mockGetAllCookies(FAKE_COOKIES)
  );

  for (const c of cookies) {
    assert.equal(typeof c.expires, "number");
    assert.equal(c.expires, Math.floor(c.expires));
  }
});

test("returns null for unknown platforms", async () => {
  const cookies = await extractCookiesForPlatform(
    "nonexistent_platform",
    mockGetAllCookies(FAKE_COOKIES)
  );

  assert.equal(cookies, null);
});

test("course platforms resolve domains from shipped cookies-domains.json", async () => {
  const udemy = await extractCookiesForPlatform(
    "udemy",
    mockGetAllCookies({
      ".udemy.com": [
        { domain: ".udemy.com", httpOnly: true, path: "/", secure: true, expirationDate: 1900000000, name: "access_token", value: "tok" },
      ],
    })
  );
  assert.ok(udemy);
  assert.equal(udemy.length, 1);
  assert.equal(udemy[0].name, "access_token");
  assert.ok(new Set(DEFAULT_PLATFORM_COOKIE_DOMAINS.hotmart).has(".hotmart.club"));
  assert.ok(new Set(DEFAULT_PLATFORM_COOKIE_DOMAINS.courseflix).has(".courseflix.net"));
  assert.ok(new Set(DEFAULT_PLATFORM_COOKIE_DOMAINS.pandavideo).has(".pandavideo.com.br"));
});

test("collectCookiesForTransfer merges multi-hop, CHIPS partitioned, storeId, and onSendHeaders Cookie", async () => {
  assert.equal(topLevelSiteOf("https://www.udemy.com/course/rust/"), "https://udemy.com");
  assert.equal(topLevelSiteOf("https://members.kiwify.com.br/lesson/1"), "https://kiwify.com.br");
  assert.equal(parseCookieHeader("a=1; b=2", "https://cdn.example.com/v.mp4").length, 2);

  const queries = [];
  const fakeGetAll = async (details) => {
    queries.push(details);
    if (details.partitionKey?.topLevelSite === "https://udemy.com" && details.url === "https://player.vimeo.com/video/1") {
      return [{ domain: ".vimeo.com", path: "/", name: "chips_tok", value: "part-1", httpOnly: true, secure: true }];
    }
    if (details.url === "https://www.udemy.com/course/rust/" && !details.partitionKey) {
      return [{ domain: ".udemy.com", path: "/", name: "access_token", value: "live-jwt", httpOnly: true, secure: true }];
    }
    if (details.domain === ".udemycdn.com" && !details.partitionKey) {
      return [{ domain: ".udemycdn.com", path: "/", name: "CloudFront-Policy", value: "cf-1", httpOnly: false, secure: true }];
    }
    return [];
  };

  const cookies = await collectCookiesForTransfer({
    urls: ["https://player.vimeo.com/video/1", "https://www.udemy.com/course/rust/"],
    domains: [".udemycdn.com"],
    topLevelUrl: "https://www.udemy.com/course/rust/",
    storeId: "firefox-container-2",
    sentCookieHeader: "access_token=from-header; extra_mem=xyz",
    sentCookieUrl: "https://www.udemy.com/course/rust/",
    getAllCookies: fakeGetAll,
  });

  assert.ok(queries.every((q) => q.storeId === "firefox-container-2"));
  const byName = new Map(cookies.map((c) => [c.name, c]));
  assert.equal(byName.get("chips_tok")?.value, "part-1");
  assert.equal(byName.get("CloudFront-Policy")?.value, "cf-1");
  // Existing httpOnly cookie from cookies.getAll must not be overwritten by header copy.
  assert.equal(byName.get("access_token")?.value, "live-jwt");
  assert.equal(byName.get("access_token")?.httpOnly, true);
  // Partitioned/header-only cookie missing from cookies.getAll IS merged.
  assert.equal(byName.get("extra_mem")?.value, "xyz");
});

test("manifests keep host_permissions store-clean without course domains", async () => {
  const chromeManifest = JSON.parse(
    await readFile(new URL("../manifest.json", import.meta.url), "utf8")
  );
  const firefoxManifest = JSON.parse(
    await readFile(new URL("../../firefox/manifest.json", import.meta.url), "utf8")
  );
  const patternHost = (pattern) => {
    const match = /^[^:]+:\/\/([^/]+)/.exec(pattern);
    return match ? match[1].toLowerCase().replace(/^\*\./, "") : "";
  };
  const matchesDomain = (host, domain) => host === domain || host.endsWith("." + domain);
  for (const manifest of [chromeManifest, firefoxManifest]) {
    const hosts = manifest.host_permissions.map(patternHost);
    assert.equal(hosts.some((h) => matchesDomain(h, "udemy.com")), false);
    assert.equal(hosts.some((h) => matchesDomain(h, "hotmart.com")), false);
    assert.ok(manifest.optional_host_permissions.includes("*://*/*"));
  }
});

test("returns null when no cookies exist for the platform", async () => {
  const cookies = await extractCookiesForPlatform(
    "twitch",
    mockGetAllCookies({})
  );

  assert.equal(cookies, null);
});

test("handles session cookies with no expirationDate", async () => {
  const cookies = await extractCookiesForPlatform(
    "reddit",
    mockGetAllCookies({
      ".reddit.com": [
        {
          domain: ".reddit.com",
          httpOnly: false,
          path: "/",
          secure: false,
          name: "session_tracker",
          value: "abc",
        },
      ],
    })
  );

  assert.ok(cookies);
  assert.equal(cookies[0].expires, 0);
});

test("extracts cookies from multiple domains for twitter", async () => {
  const cookies = await extractCookiesForPlatform(
    "twitter",
    mockGetAllCookies({
      ".twitter.com": [
        { domain: ".twitter.com", httpOnly: false, path: "/", secure: true, expirationDate: 999, name: "ct0", value: "tok1" },
      ],
      ".x.com": [
        { domain: ".x.com", httpOnly: false, path: "/", secure: true, expirationDate: 999, name: "auth_token", value: "tok2" },
      ],
    })
  );

  assert.ok(cookies);
  assert.equal(cookies.length, 2);
  assert.equal(cookies[0].domain, ".twitter.com");
  assert.equal(cookies[1].domain, ".x.com");
});

test("uses default fallback when chrome.cookies is unavailable", async () => {
  const cookies = await extractCookiesForPlatform("youtube");
  assert.equal(cookies, null);
});

test("loadPlatformCookieDomains returns the default map when no chrome resource is available", async () => {
  resetPlatformCookieDomainsCacheForTesting();
  const domains = await loadPlatformCookieDomains();

  assert.deepEqual(domains, DEFAULT_PLATFORM_COOKIE_DOMAINS);
  assert.equal(getPlatformCookieDomainsCacheSource(), "default");
});

test("loadPlatformCookieDomains is cached after the first call", async () => {
  resetPlatformCookieDomainsCacheForTesting();
  const first = await loadPlatformCookieDomains();
  const second = await loadPlatformCookieDomains();

  assert.equal(first, second);
});

test("default domains include all currently detectable platforms", async () => {
  const required = [
    "youtube",
    "instagram",
    "tiktok",
    "twitter",
    "reddit",
    "twitch",
    "vimeo",
    "bilibili",
    "pinterest",
    "bluesky",
    "telegram",
  ];
  for (const key of required) {
    assert.ok(
      Array.isArray(DEFAULT_PLATFORM_COOKIE_DOMAINS[key]) &&
        DEFAULT_PLATFORM_COOKIE_DOMAINS[key].length > 0,
      `DEFAULT_PLATFORM_COOKIE_DOMAINS missing platform ${key}`,
    );
  }
});

test("shipped cookies-domains.json matches DEFAULT_PLATFORM_COOKIE_DOMAINS", async () => {
  const jsonUrl = new URL(`../${COOKIE_DOMAINS_RESOURCE_PATH}`, import.meta.url);
  const json = JSON.parse(await readFile(jsonUrl, "utf8"));

  assert.deepEqual(
    json,
    Object.fromEntries(
      Object.entries(DEFAULT_PLATFORM_COOKIE_DOMAINS).map(([k, v]) => [k, [...v]]),
    ),
  );
});

test("extractCookiesForPlatform accepts a domainsOverride for injection testing", async () => {
  const cookies = await extractCookiesForPlatform(
    "mynewplatform",
    mockGetAllCookies({
      ".mynewplatform.com": [
        { domain: ".mynewplatform.com", httpOnly: false, path: "/", secure: true, expirationDate: 1, name: "n", value: "v" },
      ],
    }),
    { mynewplatform: [".mynewplatform.com"] },
  );

  assert.ok(cookies);
  assert.equal(cookies.length, 1);
  assert.equal(cookies[0].domain, ".mynewplatform.com");
});

test("bluesky platform is now data-driven and resolves to bsky domains", async () => {
  const cookies = await extractCookiesForPlatform(
    "bluesky",
    mockGetAllCookies({
      ".bsky.app": [
        { domain: ".bsky.app", httpOnly: true, path: "/", secure: true, expirationDate: 42, name: "auth", value: "x" },
      ],
    }),
  );

  assert.ok(cookies);
  assert.equal(cookies.length, 1);
  assert.equal(cookies[0].domain, ".bsky.app");
});

test("telegram platform is now data-driven and resolves to telegram.org", async () => {
  const cookies = await extractCookiesForPlatform(
    "telegram",
    mockGetAllCookies({
      ".telegram.org": [
        { domain: ".telegram.org", httpOnly: false, path: "/", secure: true, expirationDate: 0, name: "stel", value: "y" },
      ],
    }),
  );

  assert.ok(cookies);
  assert.equal(cookies.length, 1);
  assert.equal(cookies[0].domain, ".telegram.org");
});
