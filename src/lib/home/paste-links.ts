import { isUrl } from "./omnibox-controller";

const HTTP_LINK = /https?:\/\/[^\s,;|<>"'`，。；、！？）】》」』]+/gi;
const LOCAL_TORRENT_PATH = /^(?:\/|[a-z]:[\\/]|\\\\).*\.torrent$/i;
const TRAILING = /[.,;:!?]+$/;

const TRACKING_ANYWHERE = /^(utm_[a-z_]+|fbclid|gclid|dclid|gbraid|wbraid|msclkid|mc_eid|yclid|igsh|igshid|_hsenc|_hsmi|mkt_tok)$/i;
const TRACKING_BY_HOST: [RegExp, RegExp][] = [
  [/(^|\.)(youtube\.com|youtu\.be)$/i, /^(si|pp|feature|ab_channel)$/i],
  [/(^|\.)(x\.com|twitter\.com)$/i, /^(s|t|ref_src|ref_url)$/i],
  [/(^|\.)instagram\.com$/i, /^(img_index|utm_source)$/i],
  [/(^|\.)tiktok\.com$/i, /^(is_from_webapp|sender_device|web_id|_r|_t)$/i],
  [/(^|\.)(spotify\.com|soundcloud\.com)$/i, /^(si|in|ref|context)$/i],
  [/(^|\.)reddit\.com$/i, /^(share_id|rdt|ref|ref_source)$/i],
];
const REDIRECTS: [RegExp, RegExp, string][] = [
  [/(^|\.)youtube\.com$/i, /^\/redirect$/, "q"],
  [/^l\.facebook\.com$|^lm\.facebook\.com$/i, /^\/l\.php$/, "u"],
  [/^l\.instagram\.com$/i, /^\/$/, "u"],
  [/(^|\.)google\.[a-z.]+$/i, /^\/url$/, "q"],
  [/^out\.reddit\.com$/i, /./, "url"],
];

function parse(raw: string): URL | null {
  try {
    const url = new URL(raw);
    return url.protocol === "http:" || url.protocol === "https:" ? url : null;
  } catch {
    return null;
  }
}

function trimToken(raw: string): string {
  let s = raw.replace(TRAILING, "");
  while (/[)\]]$/.test(s)) {
    const close = s.at(-1) as ")" | "]";
    const open = close === ")" ? "(" : "[";
    if (s.split(open).length >= s.split(close).length) break;
    s = s.slice(0, -1).replace(TRAILING, "");
  }
  return s;
}

export function cleanLink(raw: string): string {
  const first = parse(raw);
  if (!first) return raw;
  let url: URL = first;
  for (let hops = 0; hops < 3; hops++) {
    const current: URL = url;
    const rule = REDIRECTS.find(([host, path]) => host.test(current.hostname) && path.test(current.pathname));
    const target: URL | null = rule ? parse(current.searchParams.get(rule[2]) ?? "") : null;
    if (!target) break;
    url = target;
  }
  const host = url.hostname;
  const byHost = TRACKING_BY_HOST.filter(([pattern]) => pattern.test(host)).map(([, names]) => names);
  for (const name of [...url.searchParams.keys()]) {
    if (TRACKING_ANYWHERE.test(name) || byHost.some((names) => names.test(name))) {
      url.searchParams.delete(name);
    }
  }
  const out = url.toString();
  return out.endsWith("?") ? out.slice(0, -1) : out;
}

export function linkKey(raw: string): string {
  const url = parse(raw);
  if (!url) return raw;
  const host = url.hostname.replace(/^(www|m|music)\./i, "").toLowerCase();
  let id: string | null = null;
  if (host === "youtu.be") id = url.pathname.slice(1).split("/")[0] || null;
  else if (host === "youtube.com") {
    id = url.searchParams.get("v") ?? url.pathname.match(/^\/(?:shorts|live|embed)\/([^/]+)/)?.[1] ?? null;
  }
  if (id) {
    const list = url.searchParams.get("list");
    const t = url.searchParams.get("t") ?? url.searchParams.get("start");
    return `youtube:${id}${list ? `&list=${list}` : ""}${t ? `&t=${t}` : ""}`;
  }
  url.hash = "";
  return `${url.protocol}//${host}${url.pathname.replace(/\/+$/, "")}${url.search}`;
}

export function linksFromPaste(text: string): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  const add = (link: string, key: string) => {
    if (seen.has(key)) return;
    seen.add(key);
    out.push(link);
  };
  for (const line of text.split(/[\r\n]+/)) {
    const path = line.trim();
    if (LOCAL_TORRENT_PATH.test(path) && !/\.torrent\s+|\s(?:https?:\/\/|magnet:|p2p:)/i.test(path)) {
      add(path, path);
      continue;
    }
    for (const token of line.split(/\s+/)) {
      if (!token) continue;
      if (/^https?:\/\//i.test(token) || token.includes("http")) {
        for (const match of token.matchAll(HTTP_LINK)) {
          const link = cleanLink(trimToken(match[0]));
          if (parse(link)) add(link, linkKey(link));
        }
      } else if (isUrl(token)) {
        add(token, token);
      }
    }
  }
  return out;
}

export function singleLinkInShareText(text: string): string | null {
  const trimmed = text.trim();
  if (!/\s/.test(trimmed) && isUrl(trimmed)) return null;
  const links = linksFromPaste(trimmed);
  return links.length === 1 && links[0] !== trimmed ? links[0] : null;
}
