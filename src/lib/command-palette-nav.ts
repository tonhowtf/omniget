import type { NavItem } from "$lib/nav-config";
import type { Superpower } from "$lib/superpowers/catalog";
import { searchPowers } from "$lib/superpowers/search";

export interface PaletteNavEntry {
  id: string;
  icon: string;
  power?: boolean;
  href: string;
  labelKey?: string;
  label?: string;
  keywords: string;
}

export function paletteNavEntries(core: NavItem[], powers: Superpower[], enabled: Record<string, boolean>): PaletteNavEntry[] {
  const coreHrefs = new Set(core.map((item) => item.href));
  return [
    ...core.map((item) => ({
      id: `nav-${item.href.slice(1) || "home"}`,
      icon: item.icon,
      href: item.href,
      labelKey: item.labelKey,
      label: item.label,
      keywords: item.keywords ?? "",
    })),
    ...powers
      .filter((entry) => enabled[entry.id] !== false && !coreHrefs.has(entry.href))
      .map((entry) => ({
        id: `nav-${entry.id}`,
        icon: entry.icon,
        power: true,
        href: entry.href,
        labelKey: entry.titleKey,
        label: entry.title,
        keywords: entry.keywords,
      })),
  ];
}

export function searchCommands<T extends { label: string; group: string; keywords?: string }>(items: T[], query: string): T[] {
  if (!query.trim()) return items;
  const commands = items.map((item) => ({
    item,
    title: item.label,
    description: item.group,
    keywords: item.keywords ?? "",
  }));
  return searchPowers(commands, query).map(({ item }) => item);
}
