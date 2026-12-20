import { CORE_NAV_ITEMS, type NavItem } from "$lib/nav-config";
import { SUPERPOWERS } from "./catalog";

export const MAX_RAIL_PINS = 6;

const SUPERPOWERS_ORDER = 30;
const CORE_HREFS = new Set(CORE_NAV_ITEMS.map((item) => item.href));
const CORE_POWER_IDS = new Set(SUPERPOWERS.filter((power) => CORE_HREFS.has(power.href)).map((power) => power.id));

export interface Pinnable {
  id: string;
  icon: string;
  titleKey?: string;
  title?: string;
  href: string;
}

const RENAMED_IDS = new Map([
  ["whatsapp", "phonechat"],
  ["discord", "guildchat"],
  ["x", "shortpost"],
  ["instagram", "photofeed"],
  ["tiktok", "clipfeed"],
  ["reddit", "forums"],
  ["pinterest", "pinboard"],
  ["github", "codehub"],
]);

export function canPin(id: string): boolean {
  return !CORE_POWER_IDS.has(id);
}

export function currentPins(pinned: string[]): string[] {
  return [...new Set(pinned.map((id) => RENAMED_IDS.get(id) ?? id))].filter(canPin);
}

export function togglePin(pinned: string[], id: string): string[] {
  return pinned.includes(id) ? pinned.filter((entry) => entry !== id) : [...pinned, id];
}

export function pinnedNavItems(catalog: Pinnable[], pinned: string[], enabled: Record<string, boolean>): NavItem[] {
  const seen = new Set(CORE_HREFS);
  const items: NavItem[] = [];
  for (const id of pinned) {
    const entry = catalog.find((power) => power.id === id);
    if (!entry || enabled[id] === false || seen.has(entry.href)) continue;
    seen.add(entry.href);
    items.push({
      href: entry.href,
      ...(entry.titleKey ? { labelKey: entry.titleKey } : { label: entry.title }),
      icon: entry.icon,
      group: "app",
      order: SUPERPOWERS_ORDER + (items.length + 1) / 10,
      pinned: true,
    });
    if (items.length === MAX_RAIL_PINS) break;
  }
  return items;
}
