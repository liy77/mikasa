// Reproduce the documented bounded agent workflow without executing Mikasa.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync, rmdirSync, unlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const [binary = 'mikasa', ...extra] = process.argv.slice(2);
if (extra.length || binary === '--help') {
  console.log('Usage: node scripts/check-agent-workflow.mjs [Mikasa executable]');
  process.exit(extra.length ? 2 : 0);
}
const tool = binary.includes('/') || binary.includes('\\') || isAbsolute(binary)
  ? resolve(binary)
  : binary;
const root = fileURLToPath(new URL('../', import.meta.url));
const temp = mkdtempSync(join(tmpdir(), 'mikasa-agent-workflow-'));
const draft = join(temp, 'repair_demo.mika');

function call(args, status) {
  const out = spawnSync(tool, args, {
    cwd: root,
    encoding: 'buffer',
    timeout: 15_000,
    maxBuffer: 512 * 1024,
    windowsHide: true,
  });
  if (out.error) throw out.error;
  assert.equal(out.status, status, `${args.join(' ')}: ${out.stderr.toString()}`);
  return { data: JSON.parse(out.stdout.toString('utf8')), bytes: out.stdout.length };
}

try {
  const source = 'examples/mikasa/contracts-combined.mika';
  const raw = readFileSync(join(root, source));
  const focused = call(['inspect', source, '--function', 'credit', '--format', 'json'], 0);
  assert.equal(focused.data.schema_version, 1);
  assert.deepEqual(focused.data.functions.map(f => f.name), ['credit']);
  assert.deepEqual(focused.data.functions[0].contracts.map(c => c.kind), ['requires', 'ensures', 'ensures']);
  assert.doesNotMatch(JSON.stringify(focused.data), /println|Inventory::new|return account.balance/);

  const compactLookup = call(['inspect', source, '--function', 'credit', '--format', 'compact'], 0);
  assert.equal(compactLookup.data[0], 'mi1');
  assert.equal(compactLookup.data[1][0][1], focused.data.functions[0].signature);
  const example = 'examples/mikasa/verify_damage.mika';
  const original = readFileSync(join(root, example));
  const broken = original.toString('utf8').replace(' && divisor > 0', '');
  assert.notEqual(broken, original.toString('utf8'));
  writeFileSync(draft, broken, 'utf8');

  const scan = file => ['verify', file, '--function', 'damage_at', '--format', 'json'];
  const opened = call(scan(draft), 1);
  const verified = call(scan(example), 0);
  const compactScan = (file, status) => call(['verify', file, '--function', 'damage_at', '--format', 'compact'],status);
  const compactOpen = compactScan(draft, 1);
  const compactVerified = compactScan(example, 0);
  for (const [named, tuple] of [[opened, compactOpen], [verified, compactVerified]]) {
    assert.equal(tuple.data[0], 'mv1');
    assert.equal(tuple.data[3], named.data.status);
    assert.equal(tuple.data[5][3], named.data.summary.omitted);
    assert(tuple.bytes < named.bytes);
  }
  assert.equal(opened.data.schema_version, 1);
  assert.equal(verified.data.schema_version, 1);
  assert.equal(opened.data.status, 'open');
  assert.equal(verified.data.status, 'proved');
  assert(verified.data.summary.proved > 0);
  assert.equal(verified.data.summary.open, 0);
  assert(opened.data.findings.some(f =>
    f.code === 'divisor_nonzero' && f.status === 'open' &&
    f.location.line > 0 && f.location.column > 0));
  assert.equal(readFileSync(draft, 'utf8'), broken);
  assert.deepEqual(readFileSync(join(root, example)), original);
  assert.deepEqual(readdirSync(temp), ['repair_demo.mika']);

  console.log(JSON.stringify({
    lookup: {
      target: 'credit',
      full_source_utf8_bytes: raw.length,
      selected_inspect_stdout_utf8_bytes: focused.bytes,
      compact_stdout_utf8_bytes: compactLookup.bytes,
    },
    check: {
      target: 'damage_at',
      open_exit: 1,
      verified_exit: 0,
      open_stdout_utf8_bytes: opened.bytes,
      verified_stdout_utf8_bytes: verified.bytes,
      compact_open_stdout_utf8_bytes: compactOpen.bytes,
      compact_verified_stdout_utf8_bytes: compactVerified.bytes,
    },
  }, null, 2));
} finally {
  try { unlinkSync(draft); } catch (error) { if (error.code !== 'ENOENT') throw error; }
  rmdirSync(temp);
}
