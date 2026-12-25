// Compile first: npm run test:runtime
const assert = require('node:assert/strict');
const { runtimeInvocation } = require('./out/runtime.js');
const manifest = require('./package.json');
const source = '/a project/main.mika';
const mikasa = '/a toolchain/mikasa';
const astra = '/a toolchain/astra';
assert.deepEqual(runtimeInvocation('astra', source, mikasa, astra), {
  command: astra, args: ['run', source],
});
assert.deepEqual(runtimeInvocation('mikasa', source, mikasa, astra), {
  command: mikasa, args: ['run', '--backend', 'native', source],
});
assert.deepEqual(runtimeInvocation('rust', source, mikasa, astra), {
  command: mikasa, args: ['run', '--backend', 'rust', source],
});
const config = manifest.contributes.configuration.properties['mikasa.runtime'];
const launch = manifest.contributes.debuggers[0].configurationAttributes.launch.properties.runtime;
for (const setting of [config, launch]) {
  assert.deepEqual(setting.enum, ['astra', 'mikasa', 'rust']);
  assert.equal(setting.default, 'astra');
  assert.match(setting.description, /native/i);
  assert.match(setting.description, /Rust/);
}
console.log('Editor runtime choices: explicit Astra VM, native Mikasa and Rust; debugger default preserved.');
