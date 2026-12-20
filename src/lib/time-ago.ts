const MAX_FORMATTER_CACHE = 32;
const rtfCache = new Map<string, Intl.RelativeTimeFormat>();
const weekdayCache = new Map<string, Intl.DateTimeFormat>();

function getCached<T>(cache: Map<string, T>, locale: string, make: (loc: string) => T): T {
  let fmt = cache.get(locale);
  if (!fmt) {
    if (cache.size >= MAX_FORMATTER_CACHE) cache.clear();
    try {
      fmt = make(locale);
    } catch {
      fmt = make("en");
    }
    cache.set(locale, fmt);
  }
  return fmt;
}

export default function timeAgo(
  input: Date | string | number | null | undefined,
  locale: string = "pt",
): string {
  if (input === null || input === undefined) return "";
  const d = input instanceof Date ? input : new Date(input);
  if (isNaN(d.getTime())) return "";

  const now = Date.now();
  const diffSec = Math.floor((now - d.getTime()) / 1000);
  if (diffSec < 0) return "";

  const loc = locale || "en";
  const rtf = getCached(rtfCache, loc, (l) => new Intl.RelativeTimeFormat(l, { numeric: "auto", style: "short" }));
  if (diffSec < 60) return rtf.format(0, "second");
  if (diffSec < 3600) return rtf.format(-Math.floor(diffSec / 60), "minute");
  if (diffSec < 86400) return rtf.format(-Math.floor(diffSec / 3600), "hour");

  const days = Math.floor(diffSec / 86400);
  if (days === 1) return rtf.format(-1, "day");
  if (days < 7) return getCached(weekdayCache, loc, (l) => new Intl.DateTimeFormat(l, { weekday: "long" })).format(d);
  if (days < 30) return rtf.format(-days, "day");
  if (days < 365) return rtf.format(-Math.max(1, Math.floor(days / 30)), "month");
  return rtf.format(-Math.max(1, Math.floor(days / 365)), "year");
}
