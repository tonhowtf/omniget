export type GdTreeNode = {
  id: string;
  title: string;
  kind: string;
  thumbnail?: string | null;
  drm?: boolean;
  note?: string;
  origin?: string;
  children?: GdTreeNode[];
  source?: { format: string; url?: string };
};

export type CurriculumCategory = "all" | "video" | "subtitle" | "attachment" | "quiz";

export type CurriculumSummary = {
  videos: number;
  subtitles: number;
  attachments: number;
  quizzes: number;
  drm: number;
  total: number;
};

type LogoFit = "contain" | "cover";
type LogoSurface = "auto" | "dark" | "light" | "brand";

export interface PlatformVisual {
  color: string;
  gradient: string;
  logoSrc: string | null;
  logoFit: LogoFit;
  logoSurface: LogoSurface;
  iconPaths: string;
}

type PlatformDef = {
  name: string;
  color: string;
  logoSrc?: string;
  logoFit?: LogoFit;
  logoSurface?: LogoSurface;
  domains?: string[];
  libraryUrl?: string;
  course?: boolean;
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
    name: "Hotmart",
    color: "#F04E23",
    logoSrc: "/brands/platforms/hotmart.webp",
    logoFit: "contain",
    logoSurface: "auto",
    domains: ["hotmart.com"],
    libraryUrl: "https://consumer.hotmart.com/",
    course: true,
    iconPaths: '<path d="M7 4v16" /><path d="M17 4v16" /><path d="M7 12h10" /><circle cx="17" cy="5.5" r="1.5" fill="currentColor" stroke="none" />',
  },
  udemy: {
    name: "Udemy",
    color: "#A435F0",
    logoSrc: "/brands/platforms/udemy.svg",
    logoFit: "contain",
    logoSurface: "auto",
    domains: ["udemy.com"],
    libraryUrl: "https://www.udemy.com/home/my-courses/learning/",
    course: true,
    iconPaths: '<path d="M7 5l5-2.5L17 5" /><path d="M7 9.5v6a5 5 0 0 0 10 0v-6" />',
  },
  branas: {
    name: "Branas",
    color: "#0EA5E9",
    logoSrc: "/brands/platforms/branas.svg",
    logoFit: "cover",
    logoSurface: "dark",
    domains: ["branas.io", "launchlab.app", "launchlms.com.br", "launchlms.io"],
    libraryUrl: "https://app.branas.io/public/login",
    course: true,
    iconPaths: '<path d="M7 5h6a3.5 3.5 0 0 1 0 7H7V5z" /><path d="M7 12h7a3.5 3.5 0 0 1 0 7H7v-7z" />',
  },
  "100tasks": {
    name: "100 Tasks",
    color: "#F06464",
    logoSrc: "/brands/platforms/100tasks.webp",
    logoFit: "contain",
    logoSurface: "dark",
    domains: ["100tasks.com"],
    libraryUrl: "https://www.100tasks.com/dashboard",
    course: true,
    iconPaths: '<path d="M9 11l3 3 7-7" /><path d="M20 12v6a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h9" />',
  },
  entregadigital: {
    name: "Entrega Digital",
    color: "#F59E0B",
    logoSrc: "/brands/platforms/entregadigital.webp",
    logoFit: "contain",
    logoSurface: "dark",
    domains: ["entregadigital.app.br", "entregadigital.com.br"],
    course: true,
    iconPaths: '<path d="M12 3l8 4.5v9L12 21l-8-4.5v-9L12 3z" /><path d="M12 12l8-4.5M12 12v9M12 12L4 7.5" />',
  },
  fisicacomrenatobrito: {
    name: "Física com Renato Brito",
    color: "#65C61B",
    logoSrc: "/brands/platforms/fisicacomrenatobrito.webp",
    logoFit: "contain",
    logoSurface: "light",
    domains: ["fisicacomrenatobrito.com.br"],
    libraryUrl: "https://app.fisicacomrenatobrito.com.br/perfil/",
    course: true,
    iconPaths: '<circle cx="12" cy="12" r="2.2" /><ellipse cx="12" cy="12" rx="9" ry="3.8" transform="rotate(30 12 12)" /><ellipse cx="12" cy="12" rx="9" ry="3.8" transform="rotate(-30 12 12)" />',
  },
  ggcheckout: {
    name: "ggCheckout",
    color: "#1463E3",
    logoSrc: "/brands/platforms/ggcheckout.webp",
    logoFit: "cover",
    logoSurface: "brand",
    domains: ["ggcheckout.app", "ggcheckout.com"],
    libraryUrl: "https://ggcheckout.app/my-purchases",
    course: true,
    iconPaths: '<path d="M6 7h12l-1 11H7L6 7z" /><path d="M9 7a3 3 0 0 1 6 0" /><path d="M10 12l2 2 3-3" />',
  },
  "tle-eliminators": {
    name: "TLE Eliminators",
    color: "#00D4AA",
    logoSrc: "/brands/platforms/tle-eliminators.webp",
    logoFit: "cover",
    logoSurface: "dark",
    domains: ["tle-eliminators.com"],
    libraryUrl: "https://dashboard.tle-eliminators.com/",
    course: true,
    iconPaths: '<polyline points="8 7 3 12 8 17" /><polyline points="16 7 21 12 16 17" /><line x1="14" y1="5" x2="10" y2="19" />',
  },
  courseflix: {
    name: "CourseFlix",
    color: "#E01E49",
    logoSrc: "/brands/platforms/courseflix.svg",
    logoFit: "contain",
    logoSurface: "light",
    domains: ["courseflix.net"],
    libraryUrl: "https://courseflix.net/",
    course: true,
    iconPaths: '<rect x="3" y="5" width="18" height="14" rx="2.5" /><polygon points="10 9 16 12 10 15 10 9" fill="currentColor" stroke="none" />',
  },
  bunkr: {
    name: "Bunkr",
    color: "#7C3AED",
    logoSrc: "/brands/platforms/bunkr.svg",
    logoFit: "contain",
    logoSurface: "auto",
    domains: ["bunkr.cr", "bunkr.si", "bunkr.su", "bunkr.ph", "bunkr.sk", "bunkr.black", "bunkrr.su", "bunkrr.org"],
    course: false,
    iconPaths: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z" />',
  },
  rocketseat: {
    name: "Rocketseat",
    color: "#8257E5",
    logoSrc: "/brands/platforms/rocketseat.webp",
    logoFit: "cover",
    logoSurface: "dark",
    domains: ["rocketseat.com.br"],
    course: true,
    iconPaths: '<path d="M12 2l-4 6h8z" /><path d="M12 8v12" /><path d="M9 18l3 4 3-4" />',
  },
  teachable: {
    name: "Teachable",
    color: "#B4CC00",
    logoSrc: "/brands/platforms/teachable.webp",
    logoFit: "cover",
    logoSurface: "brand",
    domains: ["teachable.com"],
    course: true,
    iconPaths: '<path d="M6 6h12" /><path d="M12 6v14" />',
  },
  i9educacao: {
    name: "i9 Educação",
    color: "var(--accent)",
    domains: ["i9educacao.edu.br"],
    course: true,
    iconPaths: DEFAULT_ICON_PATHS,
  },
  thinkific: {
    name: "Thinkific",
    color: "var(--accent)",
    domains: ["thinkific.com"],
    course: true,
    iconPaths: DEFAULT_ICON_PATHS,
  },
  coursera: {
    name: "Coursera",
    color: "var(--accent)",
    domains: ["coursera.org"],
    course: true,
    iconPaths: DEFAULT_ICON_PATHS,
  },
  kajabi: {
    name: "Kajabi",
    color: "#2E91FC",
    logoSrc: "/brands/platforms/kajabi.webp",
    logoFit: "cover",
    logoSurface: "dark",
    domains: ["kajabi.com", "mykajabi.com"],
    course: true,
    iconPaths: '<path d="M8 4v16" /><path d="M8 12l6-8" /><path d="M8 12c2 2 4 5 7 7" />',
  },
  skool: {
    name: "Skool",
    color: "#2E6CF6",
    logoSrc: "/brands/platforms/skool.webp",
    logoFit: "cover",
    logoSurface: "light",
    domains: ["skool.com"],
    course: true,
    iconPaths: '<path d="M17 7a5 3 0 0 0-10 0c0 2 2 3 5 5s5 1 5 3a5 3 0 0 1-10 0" />',
  },
  gumroad: {
    name: "Gumroad",
    color: "#FF90E8",
    logoSrc: "/brands/platforms/gumroad.svg",
    logoFit: "contain",
    logoSurface: "dark",
    domains: ["gumroad.com"],
    course: true,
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
    const url = new URL(normalized);
    if (url.protocol !== "https:" && url.protocol !== "http:") return null;
    host = url.hostname.toLowerCase();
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

export function sessionPlatformId(rawUrl: string, focusHelper: string, selected: string | null): string {
  if (rawUrl.trim()) return detectPlatformIdFromUrl(rawUrl) ?? "";
  return isKnownCoursePlatform(focusHelper) ? focusHelper : selected || "udemy";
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

export function protectedAlongside(node: GdTreeNode, chosen: Set<string>): string[] {
  const leaves = collectDownloadable(node);
  if (leaves.length && leaves.every((l) => chosen.has(l.id))) return protectedLeaves(node).map((l) => l.id);
  return (node.children ?? []).flatMap((child) => protectedAlongside(child, chosen));
}

export function protectedLeaves(node: GdTreeNode): GdTreeNode[] {
  if (!node.children?.length) return node.drm ? [node] : [];
  return node.children.flatMap(protectedLeaves);
}

export function countDrm(node: GdTreeNode): number {
  if (!node.children?.length) return node.drm ? 1 : 0;
  return node.children.reduce((acc, child) => acc + countDrm(child), 0);
}

export function countModules(node: GdTreeNode): number {
  return (node.children ?? []).filter((c) => !!c.children?.length).length;
}

export function isKnownCoursePlatform(id: string | null | undefined): boolean {
  if (!id) return false;
  return Boolean(PLATFORMS[id.trim().toLowerCase()]?.course);
}

export function platformName(id: string | null | undefined): string {
  const key = (id ?? "").trim().toLowerCase();
  if (!key) return "";
  return PLATFORMS[key]?.name ?? key.replace(/[-_]+/g, " ").replace(/\b\w/g, (c) => c.toUpperCase());
}

export function platformLibraryUrl(id: string | null | undefined): string | null {
  if (!id) return null;
  return PLATFORMS[id.trim().toLowerCase()]?.libraryUrl ?? null;
}

export function isLazyCourseCard(node: GdTreeNode): boolean {
  return Boolean(node.origin && !node.source && (!node.children || node.children.length === 0));
}

export function isClosedCourse(node: GdTreeNode): boolean {
  return node.kind === "folder" && !node.source && !node.origin && !node.children?.length && Boolean(node.note);
}

export function libraryEntries(tree: GdTreeNode): GdTreeNode[] {
  return (tree.children ?? []).filter((c) => isLazyCourseCard(c) || !!c.children?.length || isClosedCourse(c));
}

export function isCourseLibrary(tree: GdTreeNode): boolean {
  const children = tree.children ?? [];
  if (children.length === 0) return false;
  if (children.every(isClosedCourse)) return true;
  const lazyCards = children.filter(isLazyCourseCard);
  if (lazyCards.length > 0 && lazyCards.length === children.length) {
    return true;
  }
  if (children.length < 2) return false;
  const populated = children.filter(
    (c) => isLazyCourseCard(c) || (!!c.children?.length && (collectDownloadable(c).length > 0 || countDrm(c) > 0)),
  );
  const closed = children.filter((c) => isClosedCourse(c) && Boolean(c.thumbnail)).length;
  if (populated.length + closed < 2) return false;
  return populated.some((c) => isLazyCourseCard(c) || Boolean(c.thumbnail) || countModules(c) > 0);
}

export function nodeCategory(node: GdTreeNode): Exclude<CurriculumCategory, "all"> {
  if (node.kind === "video" || node.kind === "hls" || node.kind === "dash" || node.kind === "audio") {
    return "video";
  }
  if (node.kind === "subtitle") {
    return "subtitle";
  }
  if (
    node.kind === "quiz" ||
    (node.kind === "text" && /\b(quiz|practice|coding[- ]?exercise|assignment)\b/i.test(node.note ?? ""))
  ) {
    return "quiz";
  }
  return "attachment";
}

export function summarizeCurriculum(node: GdTreeNode): CurriculumSummary {
  const summary: CurriculumSummary = {
    videos: 0,
    subtitles: 0,
    attachments: 0,
    quizzes: 0,
    drm: 0,
    total: 0,
  };
  const visit = (n: GdTreeNode) => {
    if (n.children?.length) {
      for (const child of n.children) visit(child);
      return;
    }
    if (n.drm) {
      summary.drm += 1;
      return;
    }
    if (!n.source) return;
    summary.total += 1;
    const cat = nodeCategory(n);
    if (cat === "video") summary.videos += 1;
    else if (cat === "subtitle") summary.subtitles += 1;
    else if (cat === "quiz") summary.quizzes += 1;
    else summary.attachments += 1;
  };
  visit(node);
  return summary;
}

export function findThumbnail(node: GdTreeNode): string | null {
  if (node.thumbnail) return node.thumbnail;
  for (const child of node.children ?? []) {
    const nested = findThumbnail(child);
    if (nested) return nested;
  }
  return null;
}
