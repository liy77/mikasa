// Deterministic, non-interactive checks. Only invalid permission requests
// are sent. Never display an OS prompt or change host settings in CI.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtempSync, readFileSync, writeFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';

const [mikasa, astra] = process.argv.slice(2, 4).map(p => resolve(p));
assert(mikasa && astra, 'Pass paths to mikasa and astra, built with JIT');
const bytes = Buffer.from([0, 1, 128, 254, 255, 65, 66, 67, 0, 10, 77]);
const encoded = Buffer.from(bytes.toString('base64'));
const streams = [
  ['base64_encode_stream', encoded, bytes],
  ['base64_decode_stream', bytes, encoded],
  ['csv_rewrite', Buffer.from('"a","b"\r\n"1","two,three"\r\n'), Buffer.from('a,b\n1,"two,three"\n')],
  ['zlib_parity', bytes, bytes]
];
const services = [
  ['system_permissions', 4],
  ['system_buffer_parity', 10],
  ['services_parity', 23],
  ['crypto_parity', 10],
  ['awk_field_parity', 6],
  ['json_readers_parity', 4],
  ['math_classes', 11],
  ['math_managed', 13]
];
const concurrent = [
  ['atomic_parity', 18],
  ['time_parity', 13],
  ['sync_parity', 10],
  ['sync', '42 34 true 2000 2000 42 true 77 1 true 1 103 104 1 32 496 true false 2 51 51 0 true'],
  ['atomic_extended', '15 3 11 10 -3 -9 17 17 17 8000'],
  ['sync-owners', '20 42'],
  ['arc_vectors', '30 42 77 2 0 true'],
  ['arc_scalars', '40 41 9 99 true'],
  ['thread_channel', '42 22']
];
const all = [...services, ...concurrent, ...streams];
const selected = process.argv.slice(4);
const cases = selected.length ? all.filter(([name]) => selected.includes(name)) : all;
assert(!selected.length || cases.length === selected.length, 'Unknown or duplicate test case');
for (const [name, lines, input] of cases) {
  const cwd = mkdtempSync(join(tmpdir(), 'mikasa-system-'));
  try {
    writeFileSync(join(cwd, 'properties.kson'), 'name = "system_parity"\nversion = "1.0.0"\nedition = 2021\n');
    const source = readFileSync(new URL('../examples/native/' + name + '.mika', import.meta.url));
    writeFileSync(join(cwd, 'main.mika'), source);
    for (const [label, bin, args] of [
      ['Native', mikasa, ['run', /^(system_|services_|math_|crypto_|awk_)/.test(name) ? '--services' : '--no-services']],
      ['Astra VM', astra, ['run']],
      ['Mikasa JIT', mikasa, ['jit']],
      ['Astra JIT', astra, ['jit']],
      ['Generated Rust', mikasa, ['run', '--backend', 'rust']]
    ]) {
      const rust = label === 'Generated Rust';
      const output = execFileSync(bin, [...args, 'main.mika'], {cwd, input, timeout: rust ? 600000 : 120000});
      if (input) {
        // Cargo progress belongs to the launcher. Run the generated binary
        // separately so the entire stdout stream is compared byte for byte.
        const actual = rust ? execFileSync('cargo', ['run', '--quiet', '--manifest-path', 'dist/rust/Cargo.toml'], {cwd, input, timeout: 120000}) : output;
        assert.deepEqual(actual, lines, label + ' ' + name);
        console.log(label, name, 'OK');
        continue;
      }
      const text = output.toString('utf8');
      const values = (rust ? text.split(/> system_parity v1\.0\.0:\s*/).at(-1) : text).trim().split(/\r?\n/);
      assert.deepEqual(values, typeof lines === 'number' ? Array(lines).fill('true') : lines.split(' '), label + ' ' + name + '\n' + text);
      console.log(label, name, 'OK');
    }
  } finally {
    rmSync(cwd, {recursive: true, force: true});
  }
}
