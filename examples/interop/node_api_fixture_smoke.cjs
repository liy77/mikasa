'use strict';
// Execute with node or bun and the absolute path to the compiled .node file.
const assert = require('node:assert/strict');
const path = require('node:path');

if (process.argv.length !== 3) {
  throw new Error('Usage: node node_api_fixture_smoke.cjs PATH_TO_ADDON.node');
}
const file = path.resolve(process.argv[2]);
const addon = require(file);
assert.equal(addon.abiVersion, 3);
assert.equal(addon.add(20, 22), 42);
assert.equal(addon.add(-7, 5), -2);
assert.throws(() => addon.add('20', 22), e => e instanceof TypeError && e.code === 'MIKASA_FIXTURE_TYPE');
assert.throws(() => addon.add(1.5, 2), e => e instanceof RangeError && e.code === 'MIKASA_FIXTURE_RANGE');
assert.throws(() => addon.add(2147483647, 1), e => e instanceof RangeError && e.code === 'MIKASA_FIXTURE_RANGE');
assert.throws(() => addon.add(1, 2, 3), e => e instanceof TypeError);
assert.equal(addon.current(), 0);
assert.equal(addon.increment(40), 40);
assert.equal(addon.increment(2), 42);
assert.equal(require(file).current(), 42);
assert.throws(() => addon.increment(2147483647), e => e instanceof RangeError);
assert.equal(addon.current(), 42); // rejecting overflow does not modify state
assert.equal(addon.reset(), 0);
assert.equal(addon.current(), 0);
console.log(JSON.stringify({
  runtime: process.versions.bun ? 'bun' : 'node',
  version: process.versions.bun || process.version,
  runtimeNapi: process.versions.napi,
  addonNapi: addon.abiVersion,
  checks: 15,
  ok: true
}));
