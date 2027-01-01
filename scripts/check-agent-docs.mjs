#!/usr/bin/env node
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { missingCrates, wrongCounts } from './lib/crate-counts.mjs';

const scriptsDir = dirname(fileURLToPath(import.meta.url));
const appRoot = resolve(scriptsDir, '..');
const wsRoot = resolve(appRoot, '..');

const MAX_AGENTS_LINES = 100;

const targets = [
  { file: join(wsRoot, 'AGENTS.md'), base: wsRoot, isAgents: true },
  { file: join(appRoot, 'AGENTS.md'), base: appRoot, isAgents: true },
  { file: join(appRoot, 'ARCHITECTURE.md'), base: appRoot, isAgents: false },
  { file: join(appRoot, 'src/AGENTS.md'), base: join(appRoot, 'src'), altBase: appRoot, isAgents: true },
  { file: join(appRoot, 'src-tauri/AGENTS.md'), base: join(appRoot, 'src-tauri'), altBase: appRoot, isAgents: true },
  { file: join(appRoot, 'src-tauri/src/mcp/AGENTS.md'), base: join(appRoot, 'src-tauri/src/mcp'), altBase: join(appRoot, 'src-tauri'), isAgents: true },
  { file: join(appRoot, 'browser-extension/AGENTS.md'), base: join(appRoot, 'browser-extension'), altBase: appRoot, isAgents: true },
  { file: join(wsRoot, 'site/AGENTS.md'), base: join(wsRoot, 'site'), isAgents: true },
  { file: join(wsRoot, 'connectors/AGENTS.md'), base: join(wsRoot, 'connectors'), altBase: wsRoot, isAgents: true },
  { file: join(wsRoot, 'marketplace/AGENTS.md'), base: join(wsRoot, 'marketplace'), altBase: wsRoot, isAgents: true },
];

const KNOWN_PATH_PREFIXES = [
  'app/', 'site/', 'connectors/', 'marketplace/', 'marketing/', '_arquivo/', '.agents/',
  'src/', 'src-tauri/', 'omniget-core/', 'omniget-cli/', 'omniget-phonechat/', 'omniworld-server/',
  'omniget-atlas/', 'browser-extension/', 'claude-plugin/', 'flatpak/', 'scripts/', 'docs/',
  'static/', 'art/', 'assets/', 'deploy/', 'server/', 'data/', 'chrome/', 'firefox/', '../',
];

const IGNORE_SNIPPETS = new Set([
  'src/lib/i18n/*.json', 'docs/runbooks/*.md', 'src/data/*.json', 'src/content/copy/{en,zh,pt}.yaml',
  'dist-release/vX.Y.Z/', 'docs/releases/vX.Y.Z.md', 'src-tauri/src/commands/', 'src/commands/<área>.rs',
  'omniget-core/src/core/<área>/', 'assets/readme/', 'src/lib/<feature>/', 'src/lib/**',
  'connectors/tests/*.test.mjs', 'docs/devtools/',
]);

const LOCAL_ONLY_PATHS = new Set(['.agents/', '.agents/skills/', 'marketing/', 'scripts/ci/', 'docs/runbooks/release.md']);

function looksLikeRepoPath(token) {
  if (!token || token.includes(' ') || token.includes('://') || token.startsWith('/')) return false;
  if (token.includes('<') || token.includes('>') || token.includes('*') || token.includes('{') || token.includes('vX.Y.Z')) return false;
  if (IGNORE_SNIPPETS.has(token)) return false;
  if (token === 'AGENTS.md' || token === 'ARCHITECTURE.md' || token === 'CONTRIBUTING.md' || token === 'CLAUDE.md') return true;
  return KNOWN_PATH_PREFIXES.some((p) => token.startsWith(p));
}

const manifest = readFileSync(join(appRoot, 'src-tauri/Cargo.toml'), 'utf8');
const members = [...(manifest.match(/^members = \[([^\]]*)\]/m)?.[1] ?? '').matchAll(/"([^"]+)"/g)].map((m) => m[1]);
const crates = members.filter((m) => m.startsWith('crates/'));

const strict = process.argv.includes('--strict');
const fallbackBases = [
  wsRoot,
  appRoot,
  join(appRoot, 'src-tauri'),
  join(appRoot, 'browser-extension'),
];

const errors = [];
const warnings = [];
let checkedCount = 0;

for (const { file, base, altBase, isAgents } of targets) {
  if (!existsSync(file)) {
    if (strict || !isAgents) errors.push(`Missing doc file: ${file}`);
    continue;
  }
  checkedCount++;
  const content = readFileSync(file, 'utf8');
  const lines = content.split('\n');

  if (isAgents) {
    if (lines.length > MAX_AGENTS_LINES) {
      errors.push(`${file}: ${lines.length} lines exceeds max budget of ${MAX_AGENTS_LINES} (move procedures to docs/runbooks/)`);
    }
    if (!/Regra de preced[êe]ncia|Precedence rule/i.test(content)) {
      errors.push(`${file}: missing code-precedence rule (arXiv:2610.30571)`);
    }
  }

  for (const { said, real } of wrongCounts(content, members.length, crates.length)) {
    errors.push(`${file}: says "${said}" but the workspace has ${real}`);
  }

  const matches = content.matchAll(/`([^`\n]+)`/g);
  for (const m of matches) {
    const raw = m[1].trim().replace(/#.*$/, '');
    if (!looksLikeRepoPath(raw)) continue;
    const candidates = [resolve(base, raw)];
    if (altBase) candidates.push(resolve(altBase, raw));
    for (const fb of fallbackBases) candidates.push(resolve(fb, raw));
    if (!candidates.some((p) => existsSync(p))) {
      const report = LOCAL_ONLY_PATHS.has(raw) ? warnings : errors;
      report.push(`${file}: broken path reference \`${raw}\``);
    }
  }
}

const missing = missingCrates(readFileSync(join(appRoot, 'ARCHITECTURE.md'), 'utf8'), crates);
if (missing.length > 0) errors.push(`ARCHITECTURE.md: crates not listed: ${missing.join(', ')}`);

const commandsDir = join(appRoot, 'src-tauri/src/commands');
if (existsSync(commandsDir)) {
  const entries = readdirSync(commandsDir, { withFileTypes: true });
  const dirs = new Set(entries.filter((e) => e.isDirectory()).map((e) => e.name));
  for (const e of entries) {
    if (e.isFile() && e.name.endsWith('.rs')) {
      const stem = e.name.slice(0, -3);
      if (dirs.has(stem)) {
        warnings.push(`src-tauri/src/commands/: collision between ${e.name} and ${stem}/`);
      }
    }
  }
}

if (warnings.length > 0) {
  console.warn(`Warnings (${warnings.length}):`);
  for (const w of warnings) console.warn(`  - ${w}`);
}

if (errors.length > 0) {
  console.error(`Agent docs check FAILED (${errors.length} errors):`);
  for (const e of errors) console.error(`  - ${e}`);
  process.exit(1);
}

console.log(`Agent docs check OK (${checkedCount} files verified, 0 broken paths).`);
