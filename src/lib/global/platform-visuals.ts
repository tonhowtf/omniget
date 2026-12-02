export type GdTreeNode = {
  id: string;
  title: string;
  kind: string;
  thumbnail?: string | null;
  drm?: boolean;
  note?: string;
  children?: GdTreeNode[];
  source?: { format: string; url?: string };
};

export type LogoFit = "contain" | "cover";
export type LogoSurface = "auto" | "dark" | "light" | "brand";

export interface PlatformVisual {
  color: string;
  gradient: string;
  logoSrc: string | null;
  logoFit: LogoFit;
  logoSurface: LogoSurface;
  iconPaths: string;
}

type PlatformDef = {
  color: string;
  logoSrc?: string;
  logoFit?: LogoFit;
  logoSurface?: LogoSurface;
  domains?: string[];
  iconPaths: string;
};

const FALLBACK_COLORS = [
  "#FF9F0A",
  "#0A84FF",
  "#8B5CF6",
  "#10B981",
  "#EC4899",
  "#F59E0B",
  "#6366F1",
  "#14B8A6",
];

const DEFAULT_ICON_PATHS =
  '<path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20" /><path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z" /><path d="M10 8l5 3-5 3V8z" />';

const PLATFORMS: Record<string, PlatformDef> = {
  hotmart: {
    color: "#F04E23",
    logoSrc: "/brands/platforms/hotmart.webp",
    logoFit: "contain",
    logoSurface: "auto",
    domains: ["hotmart.com"],
    iconPaths: '<path d="M7 4v16" /><path d="M17 4v16" /><path d="M7 12h10" /><circle cx="17" cy="5.5" r="1.5" fill="currentColor" stroke="none" />',
  },
  udemy: {
    color: "#A435F0",
    logoSrc: "/brands/platforms/udemy.svg",
    logoFit: "contain",
    logoSurface: "auto",
    domains: ["udemy.com"],
    iconPaths: '<path d="M7 5l5-2.5L17 5" /><path d="M7 9.5v6a5 5 0 0 0 10 0v-6" />',
  },
  branas: {
    color: "#0EA5E9",
    logoSrc: "/brands/platforms/branas.svg",
    logoFit: "cover",
    logoSurface: "dark",
    domains: ["branas.io", "launchlab.app", "launchlms.com.br", "launchlms.io"],
    iconPaths: '<path d="M7 5h6a3.5 3.5 0 0 1 0 7H7V5z" /><path d="M7 12h7a3.5 3.5 0 0 1 0 7H7v-7z" />',
  },
  "100tasks": {
    color: "#F06464",
    logoSrc: "/brands/platforms/100tasks.webp",
    logoFit: "contain",
    logoSurface: "dark",
    domains: ["100tasks.com"],
    iconPaths: '<path d="M9 11l3 3 7-7" /><path d="M20 12v6a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h9" />',
  },
  entregadigital: {
    color: "#F59E0B",
    logoSrc: "/brands/platforms/entregadigital.webp",
    logoFit: "contain",
    logoSurface: "dark",
    domains: ["entregadigital.app.br", "entregadigital.com.br"],
    iconPaths: '<path d="M12 3l8 4.5v9L12 21l-8-4.5v-9L12 3z" /><path d="M12 12l8-4.5M12 12v9M12 12L4 7.5" />',
  },
  fisicacomrenatobrito: {
    color: "#65C61B",
    logoSrc: "/brands/platforms/fisicacomrenatobrito.webp",
    logoFit: "contain",
    logoSurface: "light",
    domains: ["fisicacomrenatobrito.com.br"],
    iconPaths: '<circle cx="12" cy="12" r="2.2" /><ellipse cx="12" cy="12" rx="9" ry="3.8" transform="rotate(30 12 12)" /><ellipse cx="12" cy="12" rx="9" ry="3.8" transform="rotate(-30 12 12)" />',
  },
  ggcheckout: {
    color: "#1463E3",
    logoSrc: "/brands/platforms/ggcheckout.webp",
    logoFit: "cover",
    logoSurface: "brand",
    domains: ["ggcheckout.app", "ggcheckout.com"],
    iconPaths: '<path d="M6 7h12l-1 11H7L6 7z" /><path d="M9 7a3 3 0 0 1 6 0" /><path d="M10 12l2 2 3-3" />',
  },
  "tle-eliminators": {
    color: "#00D4AA",
    logoSrc: "/brands/platforms/tle-eliminators.webp",
    logoFit: "cover",
    logoSurface: "dark",
    domains: ["tle-eliminators.com"],
    iconPaths: '<polyline points="8 7 3 12 8 17" /><polyline points="16 7 21 12 16 17" /><line x1="14" y1="5" x2="10" y2="19" />',
  },
  courseflix: {
    color: "#E01E49",
    logoSrc: "/brands/platforms/courseflix.svg",
    logoFit: "contain",
    logoSurface: "light",
    domains: ["courseflix.net"],
    iconPaths: '<rect x="3" y="5" width="18" height="14" rx="2.5" /><polygon points="10 9 16 12 10 15 10 9" fill="currentColor" stroke="none" />',
  },
  bunkr: {
    color: "#7C3AED",
    logoSrc: "/brands/platforms/bunkr.svg",
    logoFit: "contain",
    logoSurface: "auto",
    domains: ["bunkr.cr", "bunkr.si", "bunkr.su", "bunkr.ph", "bunkr.sk", "bunkr.black", "bunkrr.su", "bunkrr.org"],
    iconPaths: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z" />',
  },
  rocketseat: {
    color: "#8257E5",
    logoSrc: "/brands/platforms/rocketseat.webp",
    logoFit: "cover",
    logoSurface: "dark",
    domains: ["rocketseat.com.br"],
    iconPaths: '<path d="M12 2l-4 6h8z" /><path d="M12 8v12" /><path d="M9 18l3 4 3-4" />',
  },
  teachable: {
    color: "#B4CC00",
    logoSrc: "/brands/platforms/teachable.webp",
    logoFit: "cover",
    logoSurface: "brand",
    domains: ["teachable.com"],
    iconPaths: '<path d="M6 6h12" /><path d="M12 6v14" />',
  },
  kajabi: {
    color: "#2E91FC",
    logoSrc: "/brands/platforms/kajabi.webp",
    logoFit: "cover",
    logoSurface: "dark",
    domains: ["kajabi.com"],
    iconPaths: '<path d="M8 4v16" /><path d="M8 12l6-8" /><path d="M8 12c2 2 4 5 7 7" />',
  },
  skool: {
    color: "#2E6CF6",
    logoSrc: "/brands/platforms/skool.webp",
    logoFit: "cover",
    logoSurface: "light",
    domains: ["skool.com"],
    iconPaths: '<path d="M17 7a5 3 0 0 0-10 0c0 2 2 3 5 5s5 1 5 3a5 3 0 0 1-10 0" />',
  },
  gumroad: {
    color: "#FF90E8",
    logoSrc: "/brands/platforms/gumroad.svg",
    logoFit: "contain",
    logoSurface: "dark",
    domains: ["gumroad.com"],
    iconPaths: '<circle cx="12" cy="12" r="8" /><path d="M12 8a4 4 0 1 0 0 8v-4h3" />',
  },
};

function hashIndex(seed: string, length: number): number {
  let h = 2166136261;
  for (let i = 0; i < seed.length; i++) {
    h ^= seed.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return Math.abs(h) % length;
}

export function detectPlatformIdFromUrl(rawUrl: string): string | null {
  const trimmed = rawUrl.trim();
  if (!trimmed) return null;
  let host = "";
  try {
    const normalized = /^[a-z]+:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`;
    host = new URL(normalized).hostname.toLowerCase();
  } catch {
    return null;
  }
  if (!host) return null;
  for (const [id, def] of Object.entries(PLATFORMS)) {
    if (def.domains?.some((d) => host === d || host.endsWith(`.${d}`))) {
      return id;
    }
  }
  return null;
}

export function platformVisual(idOrName: string | null | undefined): PlatformVisual {
  const key = (idOrName ?? "").trim().toLowerCase();
  const known = PLATFORMS[key];
  const color = known?.color ?? FALLBACK_COLORS[hashIndex(key || "course", FALLBACK_COLORS.length)];
  const iconPaths = known?.iconPaths ?? DEFAULT_ICON_PATHS;
  const gradient = `radial-gradient(120% 90% at 15% 10%, color-mix(in srgb, ${color} 26%, transparent), transparent 65%), linear-gradient(135deg, color-mix(in srgb, ${color} 12%, var(--surface-hi, var(--surface))) 0%, var(--surface) 100%)`;
  return {
    color,
    gradient,
    logoSrc: known?.logoSrc ?? null,
    logoFit: known?.logoFit ?? "contain",
    logoSurface: known?.logoSurface ?? "auto",
    iconPaths,
  };
}

export function collectDownloadable(node: GdTreeNode): GdTreeNode[] {
  if (!node.children?.length) {
    return node.source && !node.drm ? [node] : [];
  }
  return node.children.flatMap(collectDownloadable);
}

export function countDrm(node: GdTreeNode): number {
  if (!node.children?.length) return node.drm ? 1 : 0;
  return node.children.reduce((acc, child) => acc + countDrm(child), 0);
}

export function countModules(node: GdTreeNode): number {
  return (node.children ?? []).filter((c) => !!c.children?.length).length;
}

export function isCourseLibrary(tree: GdTreeNode): boolean {
  const children = tree.children ?? [];
  if (children.length < 2) return false;
  const foldersWithItems = children.filter(
    (c) => !!c.children?.length && (collectDownloadable(c).length > 0 || countDrm(c) > 0),
  );
  if (foldersWithItems.length < 2) return false;
  return foldersWithItems.some((c) => Boolean(c.thumbnail) || countModules(c) > 0);
}

export function findThumbnail(node: GdTreeNode): string | null {
  if (node.thumbnail) return node.thumbnail;
  for (const child of node.children ?? []) {
    const nested = findThumbnail(child);
    if (nested) return nested;
  }
  return null;
}
