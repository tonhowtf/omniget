import { searchSettings, settingsEntryUrl } from "$lib/settings-search";
import { normalizeSearchText } from "$lib/search-normalize";
import { settingsHref } from "$lib/settings-navigation";
import type { CuratedDesign } from "$lib/stores/settings-store.svelte";

const CURATED_DESIGNS: readonly CuratedDesign[] = ["omniget", "tonho", "editorial", "precision", "paper-ink"];

export interface QuickSearchItem {
  id: string;
  icon?: string;
  label: string;
  subtitle?: string;
  group: string;
  keywords?: string;
  suggestedRank?: number;
  action: () => void;
}

export type QuickSearchTranslate = (key: string, vars?: Record<string, string | number>) => string;

export interface QuickSearchHandlers {
  navigate: (href: string) => void;
  toggleMode: () => void;
  applyDesign: (design: CuratedDesign) => void;
  openDownloadsFolder: () => void;
  toggleClipboardWatch: () => void;
}

export interface CuratedSettingShortcut {
  id: string;
  icon: string;
  labelKey: string;
  href: string;
  keywords: string;
  suggestedRank?: number;
}

export const CURATED_SETTING_SHORTCUTS: readonly CuratedSettingShortcut[] = [
  {
    id: "setting-theme-design",
    icon: "palette",
    labelKey: "settings.appearance.designs.gallery_title",
    href: settingsHref("appearance", "colors"),
    keywords: "theme tema temas colors cores appearance aparencia design tonho editorial precision paper ink dark light escuro claro",
    suggestedRank: 5,
  },
  {
    id: "setting-cookies",
    icon: "settings",
    labelKey: "settings.downloads.cookies.title",
    href: settingsHref("downloads", "cookies"),
    keywords: "cookies cookie login session sessao sessao autenticacao auth browser navegador chrome firefox edge brave safari udemy hotmart",
  },
  {
    id: "setting-extension",
    icon: "settings",
    labelKey: "command_palette.action_open_extension",
    href: settingsHref("integrations", "extension"),
    keywords: "extension extensao navegador browser chrome edge brave firefox pair parear conectar companion",
    suggestedRank: 4,
  },
  {
    id: "setting-subtitles",
    icon: "settings",
    labelKey: "settings.downloads.subtitles.title",
    href: settingsHref("downloads", "subtitles"),
    keywords: "subtitles legendas legenda caption captions srt vtt whisper transcript transcricao idioma",
  },
  {
    id: "setting-speed",
    icon: "settings",
    labelKey: "settings.download.speed_limit",
    href: settingsHref("advanced", "speed"),
    keywords: "speed velocidade bandwidth limite throttle limit rate connections conexoes concurrent paralelos",
  },
  {
    id: "setting-folder",
    icon: "settings",
    labelKey: "settings.download.default_output_dir",
    href: settingsHref("downloads", "files"),
    keywords: "folder pasta directory diretorio output destino salvar caminho path",
  },
  {
    id: "setting-mcp",
    icon: "world",
    labelKey: "command_palette.action_open_mcp",
    href: settingsHref("ai", "mcp"),
    keywords: "mcp claude codex cursor gemini windsurf cline ai agent agente conectar server servidor",
  },
  {
    id: "setting-language",
    icon: "settings",
    labelKey: "settings.appearance.language",
    href: settingsHref("general", "language"),
    keywords: "language idioma lingua portugues english espanol francais deutsch japanese chinese russian",
  },
  {
    id: "setting-proxy",
    icon: "settings",
    labelKey: "settings.advanced.connection_title",
    href: settingsHref("advanced", "connection"),
    keywords: "proxy vpn socks http network rede conexao connection",
  },
];

const DESIGN_I18N_KEY: Record<CuratedDesign, string> = {
  omniget: "omniget",
  tonho: "tonho",
  editorial: "editorial",
  precision: "precision",
  "paper-ink": "paper_ink",
};

const DESIGN_EXTRA_KEYWORDS: Record<CuratedDesign, string> = {
  omniget: "default padrao orange laranja hermes clean",
  tonho: "ultravioleta violet roxo ciano cyan barlow brand marca",
  editorial: "paper papel warm serif newsreader terracotta claude",
  precision: "linear vercel geist indigo dark minimal",
  "paper-ink": "eink e-ink kindle matte high contrast ibm plex mono",
};

const foldCache = new Map<string, string>();

export function foldSearchText(value: string): string {
  const cached = foldCache.get(value);
  if (cached !== undefined) return cached;
  const folded = normalizeSearchText(value);
  if (foldCache.size > 4000) foldCache.clear();
  foldCache.set(value, folded);
  return folded;
}

export function looksLikeUrl(raw: string): boolean {
  const trimmed = raw.trim();
  if (!trimmed || /\s/.test(trimmed)) return false;
  if (/^https?:\/\/\S+/i.test(trimmed)) return true;
  return /^[a-z0-9-]+(\.[a-z0-9-]+)+\/\S*/i.test(trimmed);
}

function safeTranslate(translate: QuickSearchTranslate, key: string, vars?: Record<string, string | number>): string {
  const result = translate(key, vars);
  return result === key ? "" : result;
}

export function buildDeepSettingsAndActions(
  translate: QuickSearchTranslate,
  handlers: QuickSearchHandlers,
): QuickSearchItem[] {
  const settingsGroup = safeTranslate(translate, "command_palette.group_settings") || "Settings";
  const actionsGroup = safeTranslate(translate, "command_palette.group_action") || "Actions";
  const items: QuickSearchItem[] = [];

  for (const shortcut of CURATED_SETTING_SHORTCUTS) {
    const label = safeTranslate(translate, shortcut.labelKey) || shortcut.id;
    items.push({
      id: shortcut.id,
      icon: shortcut.icon,
      label,
      group: settingsGroup,
      keywords: shortcut.keywords,
      suggestedRank: shortcut.suggestedRank,
      action: () => handlers.navigate(shortcut.href),
    });
  }

  items.push({
    id: "action-toggle-mode",
    icon: "palette",
    label: safeTranslate(translate, "command_palette.action_toggle_mode") || "Switch light / dark mode",
    group: actionsGroup,
    keywords: "dark light mode escuro claro tema theme toggle alternar",
    action: () => handlers.toggleMode(),
  });

  for (const design of CURATED_DESIGNS) {
    const key = DESIGN_I18N_KEY[design];
    const name = safeTranslate(translate, `settings.appearance.designs.${key}.name`) || design;
    const desc = safeTranslate(translate, `settings.appearance.designs.${key}.desc`);
    items.push({
      id: `action-design-${design}`,
      icon: "palette",
      label: safeTranslate(translate, "command_palette.action_theme_switch", { name }) || `Apply ${name}`,
      subtitle: desc || undefined,
      group: actionsGroup,
      keywords: `theme tema design preset ${design} ${name} ${DESIGN_EXTRA_KEYWORDS[design]}`,
      action: () => handlers.applyDesign(design),
    });
  }

  items.push({
    id: "action-open-folder",
    icon: "downloads",
    label: safeTranslate(translate, "command_palette.action_open_folder") || "Open downloads folder",
    group: actionsGroup,
    keywords: "open folder abrir pasta downloads arquivos files finder explorer",
    action: () => handlers.openDownloadsFolder(),
  });

  items.push({
    id: "action-toggle-clipboard",
    icon: "downloads",
    label: safeTranslate(translate, "command_palette.action_toggle_clipboard") || "Toggle clipboard watch",
    group: actionsGroup,
    keywords: "clipboard area de transferencia monitor watch auto paste colar",
    action: () => handlers.toggleClipboardWatch(),
  });

  return items;
}

export function buildDynamicSettingsMatches(
  query: string,
  translate: QuickSearchTranslate,
  navigate: (href: string) => void,
  existingIds: Set<string>,
  limit = 6,
): QuickSearchItem[] {
  const trimmed = query.trim();
  if (trimmed.length < 2) return [];
  const settingsGroup = safeTranslate(translate, "command_palette.group_settings") || "Settings";
  const hits = searchSettings(trimmed, (k) => translate(k));
  const out: QuickSearchItem[] = [];
  for (const entry of hits) {
    const id = `deep-setting-${entry.key}`;
    if (existingIds.has(id)) continue;
    const label = safeTranslate(translate, entry.key);
    if (!label) continue;
    const section = safeTranslate(translate, entry.sectionKey);
    const href = settingsEntryUrl(entry);
    out.push({
      id,
      icon: "settings",
      label,
      subtitle: section && section !== label ? section : undefined,
      group: settingsGroup,
      keywords: `${entry.key} ${entry.section} ${section}`,
      action: () => navigate(href),
    });
    if (out.length >= limit) break;
  }
  return out;
}

const DEFAULT_SUGGESTED_IDS = [
  "nav-global",
  "action-paste",
  "nav-downloads",
  "setting-extension",
  "setting-theme-design",
  "nav-superpowers",
];

export function getSuggestedCommands(items: QuickSearchItem[], limit = 6): QuickSearchItem[] {
  const byId = new Map(items.map((item) => [item.id, item]));
  const picked: QuickSearchItem[] = [];
  for (const id of DEFAULT_SUGGESTED_IDS) {
    const found = byId.get(id);
    if (found) picked.push(found);
    if (picked.length >= limit) return picked;
  }
  for (const item of items) {
    if (picked.some((p) => p.id === item.id)) continue;
    picked.push(item);
    if (picked.length >= limit) break;
  }
  return picked;
}

function scoreQuickItem(item: QuickSearchItem, terms: string[]): number {
  const title = foldSearchText(item.label);
  const subtitle = foldSearchText(item.subtitle ?? "");
  const group = foldSearchText(item.group);
  const keywords = foldSearchText(item.keywords ?? "");
  const combined = `${title} ${subtitle} ${group} ${keywords}`;
  let total = 0;

  for (const term of terms) {
    if (!combined.includes(term)) return -1;
    if (title === term) total += 240;
    else if (title.startsWith(term)) total += 160;
    else if (title.includes(term)) total += 110;
    else if (keywords.split(/\s+/).includes(term)) total += 85;
    else if (keywords.includes(term)) total += 60;
    else if (subtitle.includes(term)) total += 45;
    else total += 25;
  }

  // WHY: Generic top-level Settings should yield to specific deep-setting shortcuts on keyword-only matches.
  if (item.id === "nav-settings" && terms.every((term) => !title.includes(term))) {
    total -= 15;
  }

  return total;
}

export function searchQuickItems(items: QuickSearchItem[], query: string, limit = 16): QuickSearchItem[] {
  const folded = foldSearchText(query);
  if (!folded) return getSuggestedCommands(items, 6);
  const terms = folded.split(/\s+/).filter(Boolean);
  if (terms.length === 0) return getSuggestedCommands(items, 6);

  const scored: { item: QuickSearchItem; score: number; index: number }[] = [];
  for (let index = 0; index < items.length; index += 1) {
    const item = items[index];
    const score = scoreQuickItem(item, terms);
    if (score >= 0) scored.push({ item, score, index });
  }
  scored.sort((a, b) => b.score - a.score || a.index - b.index);
  return scored.slice(0, limit).map((entry) => entry.item);
}

export function buildFallbackCommands(
  query: string,
  translate: QuickSearchTranslate,
  navigate: (href: string) => void,
): QuickSearchItem[] {
  const trimmed = query.trim();
  if (!trimmed) return [];
  const actionsGroup = safeTranslate(translate, "command_palette.group_action") || "Actions";
  if (looksLikeUrl(trimmed)) {
    const hrefUrl = /^https?:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`;
    return [
      {
        id: "fallback-download-url",
        icon: "downloads",
        label: safeTranslate(translate, "command_palette.try_download_url") || "Download URL on Home",
        subtitle: hrefUrl,
        group: actionsGroup,
        action: () => navigate(`/?url=${encodeURIComponent(hrefUrl)}`),
      },
    ];
  }
  return [
    {
      id: "fallback-search-youtube",
      icon: "youtube",
      label: safeTranslate(translate, "command_palette.search_youtube", { query: trimmed }) || `Search YouTube for “${trimmed}”`,
      group: actionsGroup,
      action: () => navigate(`/youtube?q=${encodeURIComponent(trimmed)}`),
    },
  ];
}
