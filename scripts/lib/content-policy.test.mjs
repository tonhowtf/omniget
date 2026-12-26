import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { contentPolicy } from './content-policy.mjs';

const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8');

test('only scripts shipped with the app may run', () => {
  assert.deepEqual(contentPolicy['script-src'], ['self', 'wasm-unsafe-eval']);
  assert.deepEqual(contentPolicy['object-src'], ['none']);
  assert.deepEqual(contentPolicy['base-uri'], ['self']);
  assert.match(read('vite.config.js'), /csp: \{ mode: "hash", directives: contentPolicy \}/);
});

test('the page has no inline script that the policy would block', () => {
  assert.doesNotMatch(read('src/app.html'), /<script(?![^>]*\ssrc=)|\son\w+=/);
});
