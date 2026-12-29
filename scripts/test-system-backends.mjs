// Deterministic, non-interactive checks. Only invalid permission requests
// are sent. Never display an OS prompt or change host settings in CI.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtempSync, readFileSync, writeFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';

const [mikasa, astra] = process.argv.slice(2).map(p => resolve(p));
assert(mikasa && astra, 'Pass paths to mikasa and astra, built with JIT');
const cases = [
  ['system_permissions', 4],
  ['system_buffer_parity', 10],
  ['services_parity', 23],
  ['json_readers_parity', 4],
  ['math_classes', 11],
  ['math_managed', 13]
];
for (const [name, lines] of cases) {
  const cwd = mkdtempSync(join(tmpdir(), 'mikasa-system-'));
  try {
    writeFileSync(join(cwd, 'properties.kson'), 'name = "system_parity"\nversion = "1.0.0"\nedition = 2021\n');
    const source = readFileSync(new URL('../examples/native/' + name + '.mika', import.meta.url));
    writeFileSync(join(cwd, 'main.mika'), source);
    for (const [label, bin, args] of [
      ['Native', mikasa, ['run', name === 'json_readers_parity' ? '--no-services' : '--services']],
      ['Astra VM', astra, ['run']],
      ['Mikasa JIT', mikasa, ['jit']],
      ['Astra JIT', astra, ['jit']],
      ['Generated Rust', mikasa, ['run', '--backend', 'rust']]
    ]) {
      const text = execFileSync(bin, [...args, 'main.mika'], {cwd, encoding: 'utf8', timeout: 600000});
      const values = text.split(/\r?\n/).filter(line => /^(true|false)$/.test(line));
      assert.deepEqual(values, Array(lines).fill('true'), label + ' ' + name + '\n' + text);
      console.log(label, name, 'OK');
    }
  } finally {
    rmSync(cwd, {recursive: true, force: true});
  }
}
