import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { test } from 'node:test';

const tauri = resolve(import.meta.dirname, '../../src-tauri');
const { bundle } = JSON.parse(readFileSync(join(tauri, 'tauri.conf.json'), 'utf8'));
const hooks = resolve(tauri, bundle.windows.nsis.installerHooks);

test('the Windows setup stops before copying files on 32-bit Windows', () => {
  const text = readFileSync(hooks, 'utf8');
  assert.match(text, /!macro NSIS_HOOK_PREINSTALL\s+\$\{IfNot\} \$\{RunningX64\}\s+MessageBox [^\n]+64-bit[^\n]+\/SD IDOK\s+SetErrorLevel 2\s+Quit/);
});

const missing = spawnSync('makensis', ['-VERSION']).status !== 0;

test('the hook compiles in a real installer script', { skip: missing && 'makensis is not installed' }, () => {
  const dir = mkdtempSync(join(tmpdir(), 'omniget-nsis-'));
  try {
    const script = join(dir, 'setup.nsi');
    writeFileSync(script, `Unicode true\n!include "${hooks}"\nOutFile "${join(dir, 'omniget-test-setup.exe')}"\nSection\n!insertmacro NSIS_HOOK_PREINSTALL\nSectionEnd\n`);
    const built = spawnSync('makensis', ['-WX', '-V2', script], {
      encoding: 'utf8',
      env: { ...process.env, LC_ALL: 'en_US.UTF-8' },
    });
    assert.equal(built.status, 0, built.stdout + built.stderr);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('every program that ships on Windows says its name and has the icon', () => {
  const root = new URL('../../src-tauri/', import.meta.url);
  for (const crate of ['omniget-cli', 'crates/omniget-fullcontrol', 'crates/omniget-washmybelly']) {
    const build = readFileSync(new URL(`${crate}/build.rs`, root), 'utf8');
    for (const part of ['icons/icon.ico', '"ProductName"', '"FileDescription"', '"CompanyName"']) {
      assert.ok(build.includes(part), `${crate}: ${part}`);
    }
  }
});

test('a Windows release never goes out with a test certificate', () => {
  const repo = resolve(tauri, '..');
  const workflow = readFileSync(join(repo, '.github', 'workflows', 'release.yml'), 'utf8');
  assert.match(workflow, /SIGNPATH: .*!contains\(vars\.SIGNPATH_POLICY, 'test'\)/);
  assert.match(readFileSync(join(repo, 'scripts', 'release-local.mjs'), 'utf8'), /status !== "Valid"/);
});
