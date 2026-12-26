export type GuideSite = "instagram" | "youtube" | "tiktok";

export const GUIDE_SITE_NAMES: Record<GuideSite, string> = {
  instagram: "Instagram",
  youtube: "YouTube",
  tiktok: "TikTok",
};

const HOSTS: [GuideSite, string[]][] = [
  ["instagram", ["instagram.com"]],
  ["youtube", ["youtube.com", "youtu.be", "youtube-nocookie.com"]],
  ["tiktok", ["tiktok.com"]],
];

export function guideSite(url: string | null | undefined): GuideSite | null {
  let host: string;
  try {
    host = new URL(/^[a-z][a-z0-9+.-]*:/i.test(url ?? "") ? (url ?? "") : `https://${url ?? ""}`).hostname;
  } catch {
    return null;
  }
  return HOSTS.find(([, roots]) => roots.some((r) => host === r || host.endsWith(`.${r}`)))?.[0] ?? null;
}
