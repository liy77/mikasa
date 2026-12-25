// Optional, real Node-API fixture test. Never installs or downloads an SDK.
// Build from the checkout, with a C compiler and Node-API headers available.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir, homedir } from 'node:os';
import { dirname, isAbsolute, join, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const options = { runtimes: [], required: false };
const args = process.argv.slice(2);
for (let i = 0; i < args.length; i++) {
  const flag = args[i];
  if (flag === '--help') {
    console.log('Usage: node scripts/check-node-api-addon.mjs [--required] [--include DIR] [--node-lib FILE] [--cc COMPILER] [--runtime PATH ...] [--out DIR]');
    console.log('Uses the local SDK/compiler only. Windows requires a Visual Studio Developer Command Prompt.');
    process.exit(0);
  }
  if (flag === '--required') { options.required = true; continue; }
  const names = { '--include': 'include', '--node-lib': 'nodeLib', '--cc': 'cc', '--out': 'out' };
  if (!(flag === '--runtime' || Object.hasOwn(names, flag)) || i + 1 === args.length) {
    throw new Error('Unknown or incomplete option: ' + flag);
  }
  const value = args[++i];
  if (flag === '--runtime') options.runtimes.push(value);
  else options[names[flag]] = value;
}

function invoke(command, argv, cwd) {
  return spawnSync(command, argv, { cwd, encoding: 'utf8', timeout: 60_000, maxBuffer: 4 * 1024 * 1024 });
}
function available(command, check) {
  const output = invoke(command, check);
  return !output.error || output.error.code !== 'ENOENT';
}
function skip(reason) {
  const message = 'SKIP Node-API fixture: ' + reason;
  if (options.required) throw new Error(message);
  console.log(message);
}
function requireSuccess(command, output) {
  if (output.error || output.status !== 0) {
    throw new Error(command + ' failed (status ' + output.status + '):\n'
      + (output.error ? output.error.message + '\n' : '') + (output.stdout || '') + (output.stderr || ''));
  }
}

const windows = process.platform === 'win32';
const compiler = options.cc || process.env.CC || (windows ? 'cl.exe' : 'cc');
const runtimes = options.runtimes.length > 0 ? options.runtimes : ['node', 'bun'];
const active = [];
for (const rt of runtimes) {
  const result = invoke(rt, ['-p', 'JSON.stringify({version:process.version,napi:process.versions.napi,arch:process.arch})']);
  if (result.error?.code === 'ENOENT') {
    if (options.runtimes.length) throw new Error('Explicit runtime not found: ' + rt);
    console.log('SKIP runtime ' + rt + ': not installed');
    continue;
  }
  requireSuccess(rt, result);
  let info;
  try { info = JSON.parse(result.stdout); } catch (e) {
    throw new Error('Not a Node-API runtime: ' + rt, { cause: e });
  }
  if (!Number.isInteger(Number(info.napi)) || Number(info.napi) < 3 || info.arch !== process.arch) {
    if (options.runtimes.length) throw new Error('Explicit runtime needs compatible Node-API 3+ and host architecture: ' + rt);
    console.log('SKIP runtime ' + rt + ': incompatible Node-API version or architecture');
    continue;
  }
  active.push({ rt, info });
}
if (!active.length) { skip('neither an installed Node nor Bun runtime was found'); process.exit(0); }
if (!available(compiler, windows ? ['/?'] : ['--version'])) { skip('C compiler not found: ' + compiler); process.exit(0); }

// Common local Node SDK layouts. Explicit paths take precedence; SDKs are
// never downloaded by this script. node-gyp's cache is just a source of headers
// and (on Windows) the import library, not a build-time dependency.
const versions = new Set([process.version, ...active.map(x => x.info.version)].map(v => v?.replace(/^v/, '')));
const candidates = [];
for (const version of versions) {
  if (!version) continue;
  const bases = [
    process.env.LOCALAPPDATA && join(process.env.LOCALAPPDATA, 'node-gyp', 'Cache', version),
    join(homedir(), '.node-gyp', version),
    join(homedir(), '.cache', 'node-gyp', version),
  ].filter(Boolean);
  if (process.env.XDG_CACHE_HOME) bases.push(join(process.env.XDG_CACHE_HOME, 'node-gyp', version));
  for (const base of bases) candidates.push({ include: join(base, 'include', 'node'), lib: join(base, process.arch, 'node.lib') });
}
for (const include of ['/usr/include/node', '/usr/local/include/node', '/usr/include/nodejs/src']) {
  if (!windows) candidates.push({ include });
}
const explicitInclude = options.include || process.env.NODE_API_INCLUDE;
const explicitLib = options.nodeLib || process.env.NODE_API_LIB;
if (explicitInclude) {
  const include = resolve(explicitInclude);
  // Match only an explicitly selected include path; a sibling installed
  // node-gyp import library may still be selected if it belongs to it.
  const sibling = candidates.find(candidate => resolve(candidate.include) === include);
  candidates.splice(0, candidates.length, { include, lib: explicitLib || sibling?.lib });
}
if (explicitLib && !existsSync(resolve(explicitLib))) throw new Error('Explicit node.lib not found: ' + explicitLib);
const sdk = candidates.find(candidate => {
  const include = candidate.include;
  const lib = explicitLib || candidate.lib;
  return existsSync(join(include, 'node_api.h')) && existsSync(join(include, 'js_native_api.h'))
    && (!windows || (lib && existsSync(lib)));
});
if (!sdk) {
  if (explicitInclude || explicitLib) throw new Error('Explicit Node-API SDK paths are incomplete; install the matching local SDK or supply valid paths.');
  skip('missing local Node-API headers or Windows node.lib (use --include/--node-lib)');
  process.exit(0);
}
const include = resolve(sdk.include);
const library = windows ? resolve(explicitLib || sdk.lib) : null;
const ownTemp = !options.out;
const buildDir = ownTemp ? mkdtempSync(join(tmpdir(), 'mikasa-node-api-')) : resolve(options.out);
mkdirSync(buildDir, { recursive: true });
const source = join(root, 'examples', 'interop', 'node_api_fixture.c');
const smoke = join(root, 'examples', 'interop', 'node_api_fixture_smoke.cjs');
const output = join(buildDir, 'mikasa_fixture.node');

try {
  let compile;
  if (windows) {
    compile = ['/nologo', '/TC', '/std:c11', '/LD', '/O2', '/W4', '/WX', '/DBUILDING_NODE_EXTENSION',
      '/I' + include, source, '/Fomikasa_fixture.obj', '/link', '/OUT:' + output,
      library, 'delayimp.lib', '/DELAYLOAD:node.exe'];
  } else {
    const linker = process.platform === 'darwin' ? ['-bundle', '-undefined', 'dynamic_lookup'] : ['-shared'];
    compile = ['-std=c11', '-O2', '-Wall', '-Wextra', '-Werror', '-fPIC', '-I', include, ...linker, source, '-o', output];
  }
  const built = invoke(compiler, compile, buildDir);
  requireSuccess('C Node-API addon compilation', built);
  if (!existsSync(output)) throw new Error('C compiler did not create the .node addon');
  for (const { rt } of active) {
    const checked = invoke(rt, [smoke, output], buildDir);
    requireSuccess(rt + ' Node-API smoke', checked);
    console.log(checked.stdout.trim());
  }
  console.log(ownTemp ? 'Verified the real temporary .node fixture.' : 'Verified addon: ' + output);
} finally {
  if (ownTemp) {
    // Only delete the unique directory made by this script in the OS temp
    // directory. Never delete an explicit --out directory.
    const absolute = resolve(buildDir);
    const base = resolve(tmpdir()) + sep;
    if (!isAbsolute(absolute) || !absolute.startsWith(base + 'mikasa-node-api-')) {
      throw new Error('Refusing cleanup outside the fixture temp root: ' + absolute);
    }
    rmSync(absolute, { recursive: true, force: true });
  }
}
