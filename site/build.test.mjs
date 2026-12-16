import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { cp, mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';

async function fixture(t) {
  const dir = await mkdtemp(join(tmpdir(), 'mikasa-site-test-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  await mkdir(join(dir, 'assets'));
  await mkdir(join(dir, 'docs'));
  await mkdir(join(dir, 'out'));
  await cp(new URL('./build.mjs', import.meta.url), join(dir, 'build.mjs'));
  await cp(new URL('./highlight.mjs', import.meta.url), join(dir, 'highlight.mjs'));
  await writeFile(join(dir, 'assets', 'site.css'), 'main { display: block; }');
  await writeFile(join(dir, 'index.html'), '<link href="assets/site.css"><a href="docs/#start">Docs</a>');
  await writeFile(join(dir, '404.html'), '<a href="/mikasa/">Home</a>');
  await writeFile(join(dir, 'docs', 'index.html'), '<main id="start"><a href="../">Home</a></main>');
  await writeFile(join(dir, 'out', 'legacy.html'), 'Do not publish legacy output');
  return dir;
}

const run = (dir, ...args) => spawnSync(process.execPath, [join(dir, 'build.mjs'), ...args], { encoding: 'utf8' });

test('stages a project-subpath website without old generated files', async t => {
  const dir = await fixture(t);
  const out = join(dir, 'dist test');
  const result = run(dir, '--out', out);
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /Validated 3 HTML pages and 4 internal links/);
  assert.equal(await readFile(join(out, '.nojekyll'), 'utf8'), '');
  assert.match(await readFile(join(out, 'sitemap.xml'), 'utf8'), /https:\/\/liy77\.github\.io\/mikasa\/docs\//);
  await assert.rejects(readFile(join(out, 'out', 'legacy.html')), { code: 'ENOENT' });
  const second = run(dir, '--out', out);
  assert.notEqual(second.status, 0);
  assert.equal(await readFile(join(out, 'index.html'), 'utf8'), '<link href="assets/site.css"><a href="docs/#start">Docs</a>');
});

test('fails on links outside the Pages project and on missing fragments', async t => {
  const dir = await fixture(t);
  await writeFile(join(dir, 'index.html'), '<a href="/docs/">Outside</a><a href="docs/#gone">Missing</a>');
  const result = run(dir, '--check');
  assert.equal(result.status, 1);
  assert.match(result.stderr, /escapes the \/mikasa\/ project path/);
  assert.match(result.stderr, /missing page anchor/);
});

test('pre-renders annotated docs snippets for static hosting without changing source', async t => {
  const dir = await fixture(t);
  const page = join(dir, 'docs', 'index.html');
  const source = '<main id="start"><pre id="snippet"><code data-lang="mikasa">func main() { println(&quot;&lt;tag&gt;&amp;&quot;) }</code></pre></main>';
  await writeFile(page, source);
  const out = join(dir, 'rendered');
  const result = run(dir, '--out', out);
  assert.equal(result.status, 0, result.stderr);
  const artifact = await readFile(join(out, 'docs', 'index.html'), 'utf8');
  assert.match(artifact, /<span class="tok-keyword">func<\/span>/);
  assert.match(artifact, /<span class="tok-string">&quot;&lt;tag&gt;&amp;&quot;<\/span>/);
  assert.equal(artifact.replace(/<span class="tok-[a-z]+">|<\/span>/g, ''), source);
  assert.equal(await readFile(page, 'utf8'), source);
  await assert.rejects(readFile(join(out, 'highlight.mjs')), { code: 'ENOENT' });
});

test('reports the source path for missing and unsupported code languages', async t => {
  const dir = await fixture(t);
  const page = join(dir, 'docs', 'index.html');
  for (const [attribute, diagnostic] of [
    ['', /docs[\\/]index\.html: Missing or malformed data-lang/],
    [' data-lang="madeup"', /docs[\\/]index\.html: Unknown code language "madeup"/],
  ]) {
    await writeFile(page, `<main id="start"><pre><code${attribute}>sample</code></pre></main>`);
    const result = run(dir, '--check');
    assert.equal(result.status, 1);
    assert.match(result.stderr, diagnostic);
  }
});

test('stages a cache-versioned transparent web logo from an untouched original', async t => {
  const dir = await fixture(t);
  const page = join(dir, 'index.html');
  const assets = join(dir, 'assets');
  const source = '<link rel="stylesheet" href="./assets/mikasa.css"><img src="./assets/mikasa-bird.png" alt="">';
  await writeFile(page, source);
  await writeFile(join(assets, 'mikasa.css'), 'body { color: white }');
  for (const name of ['mikasa-bird.png', 'mikasa-bird-mask.svg']) {
    await cp(new URL(`./assets/${name}`, import.meta.url), join(assets, name));
  }
  const out = join(dir, 'branded');
  const result = run(dir, '--out', out);
  assert.equal(result.status, 0, result.stderr);
  const artifact = await readFile(join(out, 'index.html'), 'utf8');
  assert.match(artifact, /mikasa\.css\?v=[a-f0-9]{10}/);
  const logo = artifact.match(/(mikasa-bird-web-[a-f0-9]{10}\.svg)/)?.[1];
  assert.ok(logo);
  const svg = await readFile(join(out, 'assets', logo), 'utf8');
  assert.match(svg, /<clipPath id="bird">/);
  assert.match(svg, /<rect x="773" y="457"/);
  const embedded = svg.match(/data:image\/png;base64,([^"]+)/)?.[1];
  assert.deepEqual(Buffer.from(embedded, 'base64'), await readFile(join(assets, 'mikasa-bird.png')));
  assert.equal(await readFile(page, 'utf8'), source);
});
