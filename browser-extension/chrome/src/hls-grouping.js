const MASTER_NAMES = new Set([
  "master",
  "playlist",
  "index",
  "main",
  "manifest",
  "stream",
]);

const QUALITY_LABELS = new Set([
  "high",
  "medium",
  "low",
  "sd",
  "hd",
  "fhd",
  "uhd",
  "best",
  "auto",
]);

export function getHlsVariantToken(filename) {
  if (!filename) return "";
  const lower = String(filename).toLowerCase();
  const extStripped = lower.replace(/\.m3u8(\?.*)?$/, "");
  const base = extStripped.split("?")[0];
  if (!base) return "";
  if (MASTER_NAMES.has(base)) return "master";
  if (/^\d{3,4}p?$/.test(base)) return "master";
  if (QUALITY_LABELS.has(base)) return "master";
  return base;
}

export function getHlsGroupKey(url) {
  try {
    const u = new URL(url);
    const parts = u.pathname.split("/");
    const filename = parts.pop() || "";
    const dir = parts.join("/");
    const variant = getHlsVariantToken(filename);
    return `${u.origin}${dir}|${variant}`;
  } catch {
    return url;
  }
}

function hlsKey(url, base) {
  try {
    const u = new URL(url, base);
    return `${u.origin}${u.pathname}`;
  } catch {
    return "";
  }
}

export function playlistTracks(text, url) {
  if (typeof text !== "string" || !text.replace(/^\ufeff/, "").trimStart().startsWith("#EXTM3U")) return [];
  const lines = text.split(/\r?\n/).map((line) => line.trim());
  const tracks = [];
  for (let i = 0; i < lines.length; i++) {
    if (lines[i].startsWith("#EXT-X-STREAM-INF")) {
      const uri = lines.slice(i + 1).find((line) => line && !line.startsWith("#"));
      if (uri) tracks.push(hlsKey(uri, url));
    } else if (lines[i].startsWith("#EXT-X-MEDIA:") || lines[i].startsWith("#EXT-X-I-FRAME-STREAM-INF")) {
      const uri = /URI="([^"]+)"/.exec(lines[i])?.[1];
      if (uri) tracks.push(hlsKey(uri, url));
    }
  }
  return tracks.filter(Boolean);
}

export function mainPlaylistCandidates(items) {
  return items.filter((item) => {
    const name = hlsKey(item.url).split("/").pop() || "";
    return getHlsVariantToken(name) === "master" && MASTER_NAMES.has(name.toLowerCase().replace(/\.m3u8$/, ""));
  });
}

export function dropLooseTracks(items, texts = new Map()) {
  const covered = new Set();
  const folders = [];
  for (const item of items) {
    for (const track of playlistTracks(texts.get(item.url), item.url)) {
      if (track !== hlsKey(item.url)) covered.add(track);
    }
  }
  for (const item of mainPlaylistCandidates(items)) {
    const key = hlsKey(item.url);
    const folder = key.slice(0, key.lastIndexOf("/") + 1);
    if (/^https?:\/\/[^/]+\/.+\/$/.test(folder)) folders.push(folder);
  }
  return items.filter((item) => {
    const key = hlsKey(item.url);
    if (covered.has(key)) return false;
    const own = key.slice(0, key.lastIndexOf("/") + 1);
    return !folders.some((folder) => own !== folder && own.startsWith(folder));
  });
}
