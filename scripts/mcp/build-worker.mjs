import { spawnSync } from 'node:child_process';
import { cargoEnv } from '../cargo-env.mjs';
import { copyChanged } from '../dev/artifacts.mjs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const cargoRoot = path.join(root, 'src-tauri');
const release = !process.argv.includes('--debug');
const rust = spawnSync('rustc', ['-vV'], { encoding: 'utf8' });
if (rust.status !== 0) throw new Error('Cannot determine Rust host target');
const hostTriple = rust.stdout.match(/^host: (.+)$/m)?.[1];
const triple = process.env.TAURI_ENV_TARGET_TRIPLE || hostTriple;
if (!triple || !/^[a-zA-Z0-9_-]+$/.test(triple)) throw new Error('Invalid Rust target');
if (triple === 'universal-apple-darwin') throw new Error('Build the worker separately for each macOS architecture');
const env = cargoEnv();
const metadata = spawnSync('cargo', ['metadata', '--no-deps', '--format-version', '1'], { cwd: cargoRoot, env, encoding: 'utf8' });
if (metadata.status !== 0) throw new Error('Cannot resolve Cargo target directory');
const target = JSON.parse(metadata.stdout).target_directory;
const ext = triple.includes('windows') ? '.exe' : '';
const explicitTarget = triple !== hostTriple || process.env.OMNIGET_EXPLICIT_TARGET === '1';
const sidecars = [
  ['omniget-worker', 'omniget-worker'],
  ['omniget-elevate', 'omniget-elevate'],
  ['omniget-hook-shim', 'omniget-hook'],
];
// WHY: one Cargo invocation compiles all sidecars in parallel; omitting --target on host builds shares target/{debug,release} with `tauri dev`/`build`, and --workspace matches the app's unified feature set so omniget-core and its crates are never rebuilt twice.
const args = ['build', '--manifest-path', path.join(root, 'src-tauri/Cargo.toml'), '--workspace'];
for (const [bin] of sidecars) args.push('--bin', bin);
if (explicitTarget) args.push('--target', triple);
if (release) args.push('--release');
const result = spawnSync('cargo', args, { cwd: cargoRoot, env, stdio: 'inherit' });
if (result.status !== 0) process.exit(result.status || 1);
const outDir = explicitTarget
  ? path.join(target, triple, release ? 'release' : 'debug')
  : path.join(target, release ? 'release' : 'debug');
for (const [bin, sidecar] of sidecars) {
  const source = path.join(outDir, `${bin}${ext}`);
  const dest = path.join(root, 'src-tauri/binaries', `${sidecar}-${triple}${ext}`);
  console.log(JSON.stringify({ bin, sidecar, target: triple, ...copyChanged(source, dest) }));
}
