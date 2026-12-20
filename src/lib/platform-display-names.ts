const PLATFORM_DISPLAY_NAMES: Record<string, string> = {
  mcp_worker: "MCP",
  bilibili: "Bilibili (哔哩哔哩)",
  douyin: "Douyin (抖音)",
  kuaishou: "Kuaishou (快手)",
  xiaohongshu: "Xiaohongshu (小红书)",
  tencentvideo: "Tencent Video (腾讯视频)",
  iqiyi: "iQiyi (爱奇艺)",
  mgtv: "Mango TV (芒果TV)",
  youku: "Youku (优酷)",
  youtube: "YouTube",
  youtubemusic: "YouTube Music",
  instagram: "Instagram",
  tiktok: "TikTok",
  twitter: "X (Twitter)",
  x: "X (Twitter)",
  reddit: "Reddit",
  twitch: "Twitch",
  pinterest: "Pinterest",
  bluesky: "Bluesky",
  telegram: "Telegram",
  whatsapp: "WhatsApp",
  discord: "Discord",
  github: "GitHub",
  vimeo: "Vimeo",
  facebook: "Facebook",
  threads: "Threads",
  linkedin: "LinkedIn",
  snapchat: "Snapchat",
  soundcloud: "SoundCloud",
  spotify: "Spotify",
  bandcamp: "Bandcamp",
  dailymotion: "Dailymotion",
  kick: "Kick",
  rumble: "Rumble",
  odysee: "Odysee",
  niconico: "Niconico",
  pixiv: "Pixiv",
  udemy: "Udemy",
  hotmart: "Hotmart",
  courseflix: "CourseFlix",
  branas: "Branas",
  kiwify: "Kiwify",
  teachable: "Teachable",
  kajabi: "Kajabi",
  alura: "Alura",
  rocketseat: "Rocketseat",
  coursera: "Coursera",
  skillshare: "Skillshare",
  domestika: "Domestika",
  eduzz: "Eduzz",
  memberkit: "Memberkit",
  nutror: "Nutror",
  magnet: "BitTorrent",
  p2p: "P2P",
  direct_file: "Direct file",
};

export function platformDisplayName(raw: string): string {
  const key = raw.trim();
  if (!key) return "";
  const lower = key.toLowerCase();
  if (PLATFORM_DISPLAY_NAMES[lower]) return PLATFORM_DISPLAY_NAMES[lower];
  if (lower.startsWith("course:")) {
    const id = lower.slice("course:".length);
    return PLATFORM_DISPLAY_NAMES[id] || (id ? id.charAt(0).toUpperCase() + id.slice(1) : "Course");
  }
  return key.charAt(0).toUpperCase() + key.slice(1);
}
