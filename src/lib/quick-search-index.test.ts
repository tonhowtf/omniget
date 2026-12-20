import { readFileSync } from "node:fs";
import { describe, expect, it, vi } from "vitest";
import { CORE_NAV_ITEMS } from "./nav-config";
import { SUPERPOWERS } from "./superpowers/catalog";
import { paletteNavEntries } from "./command-palette-nav";
import {
  buildDeepSettingsAndActions,
  buildFallbackCommands,
  CURATED_SETTING_SHORTCUTS,
  getSuggestedCommands,
  looksLikeUrl,
  searchQuickItems,
  type QuickSearchItem,
} from "./quick-search-index";

const MOCK_DICT: Record<string, string> = {
  "nav.home": "Home",
  "nav.downloads": "Downloads",
  "nav.global": "Courses & Sites",
  "nav.superpowers": "Tools",
  "nav.world": "Canvas",
  "nav.settings": "Settings",
  "nav.community": "About & community",
  "phonechat.title": "WhatsApp",
  "guildchat.title": "Discord",
  "tube.title": "YouTube & Music",
  "social.shortpost.title": "X (Twitter)",
  "social.photofeed.title": "Instagram",
  "social.clipfeed.title": "TikTok",
  "social.forums.title": "Reddit",
  "social.pinboard.title": "Pinterest",
  "social.codehub.title": "GitHub",
  "settings.appearance.designs.gallery_title": "Design system",
  "settings.appearance.designs.omniget.name": "OmniGet",
  "settings.appearance.designs.tonho.name": "Tonho",
  "settings.appearance.designs.editorial.name": "Editorial",
  "settings.appearance.designs.precision.name": "Precision",
  "settings.appearance.designs.paper_ink.name": "Paper & Ink",
  "settings.downloads.cookies.title": "Accounts and cookies",
  "settings.downloads.subtitles.title": "Subtitles",
  "settings.download.speed_limit": "Speed limit",
  "settings.download.default_output_dir": "Download folder",
  "settings.appearance.language": "Language",
  "settings.advanced.connection_title": "Connection",
  "command_palette.group_settings": "Settings",
  "command_palette.group_action": "Actions",
  "command_palette.action_open_extension": "Connect browser extension",
  "command_palette.action_open_mcp": "Connect AI agent (MCP)",
  "command_palette.action_toggle_mode": "Switch light / dark mode",
  "command_palette.action_open_folder": "Open downloads folder",
  "command_palette.action_toggle_clipboard": "Toggle clipboard watch",
  "command_palette.try_download_url": "Download URL on Home",
};

function translate(key: string, vars?: Record<string, string | number>): string {
  if (key === "command_palette.action_theme_switch") return `Apply ${vars?.name ?? ""} theme`;
  if (key === "command_palette.search_youtube") return `Search YouTube for “${vars?.query ?? ""}”`;
  return MOCK_DICT[key] ?? key;
}

function buildTestItems() {
  const navigate = vi.fn();
  const applyDesign = vi.fn();
  const toggleMode = vi.fn();
  const nav = paletteNavEntries(CORE_NAV_ITEMS, SUPERPOWERS, {}).map<QuickSearchItem>((entry) => ({
    id: entry.id,
    icon: entry.icon,
    label: entry.label ?? translate(entry.labelKey ?? ""),
    group: entry.power ? "Tools" : "Navigate",
    keywords: entry.keywords,
    action: () => navigate(entry.href),
  }));
  const pasteAction: QuickSearchItem = {
    id: "action-paste",
    label: "Paste URL from clipboard",
    group: "Actions",
    keywords: "paste clipboard url",
    action: vi.fn(),
  };
  const deep = buildDeepSettingsAndActions(translate, {
    navigate,
    toggleMode,
    applyDesign,
    openDownloadsFolder: vi.fn(),
    toggleClipboardWatch: vi.fn(),
  });
  return { items: [...nav, pasteAction, ...deep], navigate, applyDesign, toggleMode };
}

describe("quick-search-index", () => {
  it("matches Persian settings when entered with an Arabic keyboard", () => {
    const item = { id: "settings", label: "تنظیمات", group: "ابزارها", action: vi.fn() };
    expect(searchQuickItems([item], "تنظيمات")).toEqual([item]);
  });

  it("returns 6 curated suggestions when query is empty", () => {
    const { items } = buildTestItems();
    const suggested = getSuggestedCommands(items);
    expect(suggested).toHaveLength(6);
    expect(suggested[0].id).toBe("nav-global");
    expect(suggested.map((s) => s.id)).toContain("setting-theme-design");
    expect(suggested.map((s) => s.id)).toContain("setting-extension");
  });

  it("finds natural Portuguese and English keywords across courses, tools, and deep settings", () => {
    const { items } = buildTestItems();

    expect(searchQuickItems(items, "udemy")[0].id).toBe("nav-global");
    expect(searchQuickItems(items, "curso")[0].id).toBe("nav-global");
    expect(searchQuickItems(items, "whatsapp")[0].id).toBe("nav-phonechat");
    expect(searchQuickItems(items, "legendas").some((r) => r.id === "setting-subtitles")).toBe(true);
    expect(searchQuickItems(items, "cookies").some((r) => r.id === "setting-cookies")).toBe(true);
    expect(searchQuickItems(items, "extensão")[0].id).toBe("setting-extension");
    expect(searchQuickItems(items, "velocidade").some((r) => r.id === "setting-speed")).toBe(true);
    expect(searchQuickItems(items, "tonho").some((r) => r.id === "action-design-tonho")).toBe(true);
    expect(searchQuickItems(items, "tema").some((r) => r.id === "setting-theme-design")).toBe(true);
    expect(searchQuickItems(items, "claude mcp").some((r) => r.id === "setting-mcp")).toBe(true);
  });

  it("executes 1-click theme action cleanly", () => {
    const { items, applyDesign } = buildTestItems();
    const tonho = searchQuickItems(items, "tonho").find((r) => r.id === "action-design-tonho");
    expect(tonho).toBeDefined();
    tonho!.action();
    expect(applyDesign).toHaveBeenCalledWith("tonho");
  });

  it("builds URL download fallback or YouTube search fallback on zero results", () => {
    const navigate = vi.fn();
    expect(looksLikeUrl("https://www.udemy.com/course/rust")).toBe(true);
    expect(looksLikeUrl("lofi hip hop")).toBe(false);

    const urlFallback = buildFallbackCommands("https://example.com/video.mp4", translate, navigate);
    expect(urlFallback[0].id).toBe("fallback-download-url");
    urlFallback[0].action();
    expect(navigate).toHaveBeenCalledWith("/?url=https%3A%2F%2Fexample.com%2Fvideo.mp4");

    const ytFallback = buildFallbackCommands("rust async tutorial", translate, navigate);
    expect(ytFallback[0].id).toBe("fallback-search-youtube");
    ytFallback[0].action();
    expect(navigate).toHaveBeenCalledWith("/youtube?q=rust%20async%20tutorial");
  });

  it("resolves every curated setting shortcut labelKey in en.json without raw setting- IDs", () => {
    const en = JSON.parse(readFileSync("src/lib/i18n/en.json", "utf8")) as Record<string, unknown>;
    const lookup = (key: string): string => {
      const value = key.split(".").reduce<unknown>(
        (acc, part) => (acc && typeof acc === "object" ? (acc as Record<string, unknown>)[part] : undefined),
        en,
      );
      return typeof value === "string" ? value : key;
    };

    for (const shortcut of CURATED_SETTING_SHORTCUTS) {
      const resolved = lookup(shortcut.labelKey);
      expect(resolved, shortcut.id).not.toBe(shortcut.labelKey);
      expect(resolved.trim().length, shortcut.id).toBeGreaterThan(0);
    }

    const built = buildDeepSettingsAndActions(lookup, {
      navigate: vi.fn(),
      toggleMode: vi.fn(),
      applyDesign: vi.fn(),
      openDownloadsFolder: vi.fn(),
      toggleClipboardWatch: vi.fn(),
    });
    for (const item of built) {
      expect(item.label.startsWith("setting-"), item.id).toBe(false);
      expect(item.label.includes("settings."), item.id).toBe(false);
    }
  });
});
