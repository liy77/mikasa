import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';

const [mikasaPath, astraPath] = process.argv.slice(2);
if (!mikasaPath || !astraPath) {
  throw new Error('Usage: node scripts/check-text-data.mjs path-to-mikasa path-to-astra');
}
const expected = [
  'scalars 3',
  'slice \u{1f980}e',
  'roundtrip \u00e9\u{1f980}e',
  'reject text_data: invalid UTF-8 at byte 1',
  'reject text_data: scalar interval is out of range',
  'unique 3 -1 0',
];
const tempRoot = realpathSync(tmpdir());
const cwd = realpathSync(mkdtempSync(join(tempRoot, 'mikasa-text-data-')));
assert.equal(dirname(cwd), tempRoot);
try {
  copyFileSync(new URL('../examples/mikasa/text_data.mika', import.meta.url), join(cwd, 'main.mika'));
  writeFileSync(join(cwd,'properties.kson'), 'name = "text_data_example"\nversion = "0.1.0"\nedition = 2021\n');
  const env = { ...process.env, CARGO_NET_OFFLINE: 'true', NO_COLOR: '1' };
  for (const [kind, exe, args] of [
    ['Mikasa/Rust', mikasaPath, ['--release', 'run', '--backend', 'rust', 'main.mika']],
    ['Astra VM', astraPath, ['run', 'main.mika']],
  ]) {
    const run = spawnSync(resolve(exe), args, { cwd, env, encoding: 'utf8', timeout: 180_000 });
    if (run.error) throw run.error;
    const output = run.stdout + run.stderr;
    assert.doesNotMatch(output, /running via astra/i);
    assert.equal(run.status, 0, output);
    const rows = run.stdout.split(/\r?\n/).filter((row) => /^(scalars|slice|roundtrip|reject|unique|unexpected) /.test(row));
    assert.deepEqual(rows, expected, output);
    console.log(kind + ': Unicode offsets, byte roundtrip, malformed UTF-8 and stable unique agree');
  }
} finally {
  // The generated Cargo output is confined to this one new scratch project.
  rmSync(cwd, { force: true, recursive: true });
}
