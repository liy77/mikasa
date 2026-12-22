// Usage: node scripts/bench-borrow-explain.mjs /path/to/mikasa
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

if (!process.argv[2]) throw new Error('usage: node scripts/bench-borrow-explain.mjs /path/to/mikasa');
const cwd = fileURLToPath(new URL('../tests/fixtures/borrow-explain/', import.meta.url));
const fixture = 'platformer-score.mika';
const source = readFileSync(resolve(cwd, fixture));
const result = spawnSync(resolve(process.argv[2]), ['fix', '--explain', fixture], {cwd});
if (result.error) throw result.error;
assert.equal(result.status, 1, result.stderr.toString() + result.stdout.toString());
const report = JSON.parse(result.stdout);
assert.equal(report.status, 'borrow_conflict');
assert.equal(report.diagnostic.owner, 'score');
assert.equal(report.diagnostic.loan, 'old_score');
assert.deepEqual(readFileSync(resolve(cwd, fixture)), source);
const jsonBytes = result.stdout.length;
console.log(JSON.stringify({fixture, sourceBytes: source.length, jsonBytes,
  percentFewerBytes: Number((100 * (1 - jsonBytes / source.length)).toFixed(1))}));
