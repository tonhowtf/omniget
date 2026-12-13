import { escapeHtml } from "$lib/markdown";
import { readMarkup } from "$lib/text-markup";

const ALLOWED = new Set(["p", "i", "b", "ol", "ul", "li", "em", "strong"]);

type DictionaryEntry = {
  partOfSpeech?: unknown;
  definitions?: { definition?: unknown }[];
};

export function plainDefinitionHtml(html: string): string {
  return readMarkup(
    html,
    (text) => text.replaceAll("<", "&lt;"),
    (name, closing) => ALLOWED.has(name) ? `<${closing ? "/" : ""}${name}>` : "",
  );
}

export function definitionsHtml(entries: DictionaryEntry[]): string {
  return entries
    .slice(0, 4)
    .map((entry) => {
      const items = (entry.definitions ?? [])
        .slice(0, 4)
        .map((d) => `<li>${plainDefinitionHtml(String(d.definition ?? ""))}</li>`)
        .join("");
      return `<p><i>${escapeHtml(String(entry.partOfSpeech ?? ""))}</i></p><ol>${items}</ol>`;
    })
    .join("");
}
