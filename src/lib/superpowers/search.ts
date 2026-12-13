export interface Searchable {
  title: string;
  description: string;
  keywords: string;
  category?: string;
  tags?: string[];
}

interface FoldedEntry {
  title: string;
  text: string;
  rawTitle: string;
  rawDesc: string;
  rawKeywords: string;
}

const foldedCache = new WeakMap<Searchable, FoldedEntry>();

function fold(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLocaleLowerCase();
}

function getFolded(item: Searchable): FoldedEntry {
  const cached = foldedCache.get(item);
  if (
    cached &&
    cached.rawTitle === item.title &&
    cached.rawDesc === item.description &&
    cached.rawKeywords === item.keywords
  ) {
    return cached;
  }
  const entry: FoldedEntry = {
    title: fold(item.title),
    text: fold([item.title, item.keywords, item.description, item.category ?? "", ...(item.tags ?? [])].join(" ")),
    rawTitle: item.title,
    rawDesc: item.description,
    rawKeywords: item.keywords,
  };
  foldedCache.set(item, entry);
  return entry;
}

function rank(title: string, phrase: string, words: string[]): number {
  if (title.startsWith(phrase)) return 0;
  if (words.every((word) => title.includes(word))) return 1;
  return 2;
}

export function searchPowers<T extends Searchable>(items: T[], query: string): T[] {
  const phrase = fold(query).trim();
  if (!phrase) return items;
  const words = phrase.split(/\s+/);
  const hits: { item: T; score: number }[] = [];
  for (const item of items) {
    const folded = getFolded(item);
    if (words.every((word) => folded.text.includes(word))) {
      hits.push({ item, score: rank(folded.title, phrase, words) });
    }
  }
  hits.sort((a, b) => a.score - b.score);
  return hits.map(({ item }) => item);
}
