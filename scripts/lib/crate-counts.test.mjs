import assert from 'node:assert/strict';
import { test } from 'node:test';
import { missingCrates, wrongCounts } from './crate-counts.mjs';

test('a wrong count of members or crates is reported with the real one', () => {
  const text = 'Cargo com **24 membros** e 18 crates; `src-tauri/crates/` (17 crates)';
  assert.deepEqual(wrongCounts(text, 24, 18), [{ said: '17 crates', real: 18 }]);
  assert.deepEqual(wrongCounts(text, 25, 18).map((w) => w.said), ['24 membros', '17 crates']);
});

test('a crate that the map does not list is named', () => {
  assert.deepEqual(missingCrates('`omniget-link`', ['crates/omniget-link', 'crates/omniget-new']), ['omniget-new']);
});
