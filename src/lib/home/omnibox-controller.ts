import type { ExternalUrlEvent } from "../stores/external-url-store.svelte";

export type OmniState =
  | { kind: "idle" }
  | { kind: "detecting" }
  | { kind: "detected"; info: PlatformInfo }
  | { kind: "unsupported"; instagramHint?: ReturnType<typeof instagramLinkHint> }
  | { kind: "preparing"; platform: string }
  | { kind: "batch"; urls: string[] }
  | { kind: "searching" }
  | { kind: "search-results"; results: SearchResult[] }
  | { kind: "search-empty" }
  | { kind: "error"; message: string; originalUrl: string; platform: string };

export type PlatformInfo = {
  platform: string;
  supported: boolean;
  content_id: string | null;
  content_type: string | null;
};

export function instagramLinkHint(info: PlatformInfo) {
  if (info.supported || info.platform !== "instagram") return undefined;
  return info.content_type === "story" ? "omnibox.instagram_story_unsupported" : "errors.unsupported_url";
}

export type SearchResult = {
  id: string;
  title: string;
  author: string;
  duration: number | null;
  thumbnail_url: string | null;
  url: string;
  platform: string;
};

export type HomeInputMode = "url" | "batch" | "torrent" | "p2p";

export type MoreAction = "batch" | "torrent" | "p2p" | "advanced";

export type HomeArt = "idle" | "analyzing" | "success" | "error" | "unsupported" | "drop";

export function inputFromPrefill(event: Omit<ExternalUrlEvent, "id">) {
  if (event.action !== "prefill") return null;
  return { url: event.url, pasted: event.source === "clipboard" };
}

export function selectionBlocked(loading: boolean, total: number, selected: number, requireEntries = false): boolean {
  return loading || (total > 0 ? selected === 0 : requireEntries);
}

export function failedBatchUrls(urls: string[], results: PromiseSettledResult<unknown>[]): string[] {
  return urls.filter((_, i) => results[i].status === "rejected");
}

export function isUrl(value: string): boolean {
  return (
    value.startsWith("http://") ||
    value.startsWith("https://") ||
    value.startsWith("magnet:") ||
    value.startsWith("p2p:") ||
    /\.torrent$/i.test(value)
  );
}
