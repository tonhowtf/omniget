#!/usr/bin/env node
// @ts-nocheck

import fs from "fs";
import path from "path";
import { fileURLToPath } from "url";
import { hardcodedStrings, missingKeys } from "./i18n-scan.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const defaultRoot = path.join(__dirname, "..");

/**
 * @param {Record<string, unknown>} obj
 * @param {string} [prefix]
 * @param {Record<string, unknown>} [out]
 * @returns {Record<string, unknown>}
 */
function flatValues(obj, prefix = "", out = {}) {
  for (const [key, value] of Object.entries(obj)) {
    const fullKey = prefix ? `${prefix}.${key}` : key;
    if (typeof value === "object" && value !== null && !Array.isArray(value)) {
      flatValues(/** @type {Record<string, unknown>} */ (value), fullKey, out);
    } else {
      out[fullKey] = value;
    }
  }
  return out;
}

/** @param {unknown} text */
function looksTranslatable(text) {
  return typeof text === "string" && /[a-z]{3,}.*\s.*[a-z]{3,}/i.test(text.replace(/\{\{\w+\}\}/g, ""));
}

/**
 * @param {string} dir
 * @param {string[]} [out]
 * @returns {string[]}
 */
function walk(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name !== "dev" && entry.name !== "_kitchen-sink") walk(full, out);
    } else if (/\.(svelte|ts)$/.test(entry.name) && !/\.test\.ts$/.test(entry.name)) {
      out.push(full);
    }
  }
  return out;
}

export function runI18nCheck({
  root = defaultRoot,
  strict = false,
  acceptUntranslated = false,
  updateBaseline = false,
} = {}) {
  const i18nDir = path.join(root, "src", "lib", "i18n");
  const enPath = path.join(i18nDir, "en.json");
  if (!fs.existsSync(enPath)) {
    console.error("Error: en.json not found at", enPath);
    return { ok: false, exitCode: 1 };
  }

  const enValues = flatValues(JSON.parse(fs.readFileSync(enPath, "utf-8")));
  const enKeys = Object.keys(enValues);
  const enKeySet = new Set(enKeys);
  const otherLocales = fs
    .readdirSync(i18nDir)
    .filter((f) => f.endsWith(".json") && f !== "en.json")
    .sort();

  const parsedLocales = new Map();
  let hadMismatch = false;
  for (const file of otherLocales) {
    try {
      const values = flatValues(JSON.parse(fs.readFileSync(path.join(i18nDir, file), "utf-8")));
      parsedLocales.set(file, values);
      const localeKeySet = new Set(Object.keys(values));
      let missing = 0;
      let extra = 0;
      for (const k of enKeys) if (!localeKeySet.has(k)) missing++;
      for (const k of localeKeySet) if (!enKeySet.has(k)) extra++;
      if (missing > 0 || extra > 0) {
        hadMismatch = true;
        console.warn(`[${file}] missing: ${missing}, extra: ${extra}`);
      }
    } catch (err) {
      hadMismatch = true;
      const msg = err instanceof Error ? err.message : String(err);
      console.warn(`[${file}] failed to parse: ${msg}`);
    }
  }

  if (!hadMismatch) {
    console.log(`${enKeySet.size} keys; all ${otherLocales.length} other locales in sync with en.json`);
  } else if (strict) {
    console.error("i18n strict mode: locales out of sync with en.json — aborting.");
    return { ok: false, exitCode: 1 };
  }

  const baselinePath = path.join(root, "scripts", "i18n-untranslated-baseline.json");
  const translatableKeys = enKeys.filter((k) => looksTranslatable(enValues[k]));
  /** @type {Record<string, string[]>} */
  const untranslated = {};
  for (const file of otherLocales) {
    const locale = file.replace(/\.json$/, "");
    const values = parsedLocales.get(file);
    if (!values) {
      untranslated[locale] = [];
      continue;
    }
    untranslated[locale] = translatableKeys
      .filter((k) => values[k] === enValues[k])
      .sort();
  }

  /** @type {Record<string, string[]>} */
  const baseline = fs.existsSync(baselinePath)
    ? JSON.parse(fs.readFileSync(baselinePath, "utf-8"))
    : {};
  let newUntranslated = 0;
  for (const [locale, keys] of Object.entries(untranslated)) {
    const known = new Set(baseline[locale] ?? []);
    const fresh = keys.filter((k) => !known.has(k));
    newUntranslated += fresh.length;
    for (const k of fresh.slice(0, 20)) console.warn(`[${locale}.json] not translated: ${k}`);
    if (fresh.length > 20) console.warn(`[${locale}.json] … and ${fresh.length - 20} more not translated`);
  }

  if (acceptUntranslated || updateBaseline) {
    /** @type {Record<string, string[]>} */
    const next = {};
    for (const [locale, keys] of Object.entries(untranslated)) {
      const known = new Set(baseline[locale] ?? []);
      next[locale] = acceptUntranslated ? keys : keys.filter((k) => known.has(k));
    }
    fs.writeFileSync(baselinePath, JSON.stringify(next, null, 1) + "\n");
  }

  const total = Object.values(untranslated).reduce((n, k) => n + k.length, 0);
  console.log(`${total} texts still in English across ${otherLocales.length} locales (${newUntranslated} new)`);
  if (newUntranslated > 0 && strict && !acceptUntranslated) {
    console.error(
      "i18n strict mode: new texts are the same as English. Translate them, or accept them on purpose with node scripts/check-i18n.js --accept-untranslated.",
    );
    return { ok: false, exitCode: 1 };
  }

  const srcDir = path.join(root, "src");
  let codeProblems = 0;
  for (const file of walk(srcDir)) {
    const source = fs.readFileSync(file, "utf-8");
    const rel = path.relative(root, file);
    for (const key of missingKeys(source, enKeySet)) {
      codeProblems++;
      console.warn(`[${rel}] key not in en.json: ${key}`);
    }
    if (file.endsWith(".svelte")) {
      for (const text of hardcodedStrings(source)) {
        codeProblems++;
        console.warn(`[${rel}] text outside i18n: "${text}"`);
      }
    }
  }
  if (codeProblems > 0 && strict) {
    console.error(`i18n strict mode: ${codeProblems} string problem(s) in the code — aborting.`);
    return { ok: false, exitCode: 1 };
  }

  return { ok: true, exitCode: 0, total, newUntranslated, codeProblems };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const argv = process.argv.slice(2);
  const res = runI18nCheck({
    strict: argv.includes("--strict"),
    acceptUntranslated: argv.includes("--accept-untranslated"),
    updateBaseline: argv.includes("--update-baseline"),
  });
  process.exit(res.exitCode);
}
