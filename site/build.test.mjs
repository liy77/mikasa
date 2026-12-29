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
  await cp(new URL('./reference.mjs', import.meta.url), join(dir, 'reference.mjs'));
  await cp(new URL('./library-guides.mjs', import.meta.url), join(dir, 'library-guides.mjs'));
  await cp(new URL('./library-comparisons.mjs', import.meta.url), join(dir, 'library-comparisons.mjs'));
  await cp(new URL('./cli-benchmarks.mjs', import.meta.url), join(dir, 'cli-benchmarks.mjs'));
  await cp(new URL('./image-playground.mjs', import.meta.url), join(dir, 'image-playground.mjs'));
  await cp(new URL('./effect-lessons.mjs', import.meta.url), join(dir, 'effect-lessons.mjs'));
  await cp(new URL('./effect-playground.mjs', import.meta.url), join(dir, 'effect-playground.mjs'));
  await cp(new URL('./uikit-playground.mjs', import.meta.url), join(dir, 'uikit-playground.mjs'));
  await cp(new URL('./asm-playground.mjs', import.meta.url), join(dir, 'asm-playground.mjs'));
  await cp(new URL('./social-preview.mjs', import.meta.url), join(dir, 'social-preview.mjs'));
  await cp(new URL('./doc-examples.mjs', import.meta.url), join(dir, 'doc-examples.mjs'));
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
  assert.match(await readFile(join(out, 'index.html'), 'utf8'), /<link href="assets\/site\.css\?v=[0-9a-f]{10}"><a href="docs\/#start">Docs<\/a>/);
  assert.equal(await readFile(join(dir,'index.html'),'utf8'), '<link href="assets/site.css"><a href="docs/#start">Docs</a>');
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

test('publishes Mikasa interpolation with expression colors and unchanged copy text', async t => {
  const dir = await fixture(t);
  const page = join(dir, 'docs', 'index.html');
  const source = '<main id="start"><pre><code data-lang="mikasa">println(&quot;&lt;tag&gt; ${name}: ${count + 2}&amp;&quot;)</code></pre></main>';
  await writeFile(page, source);
  const out = join(dir, 'interpolation');
  const result = run(dir, '--out', out);
  assert.equal(result.status, 0, result.stderr);
  const artifact = await readFile(join(out, 'docs', 'index.html'), 'utf8');
  assert.match(artifact, /<span class="tok-string">&quot;&lt;tag&gt; <\/span>/);
  assert.match(artifact, /<span class="tok-variable">name<\/span>/);
  assert.match(artifact, /<span class="tok-variable">count<\/span>/);
  assert.match(artifact, /<span class="tok-number">2<\/span>/);
  assert.match(artifact, /<span class="tok-string">&amp;&quot;<\/span>/);
  assert.equal(artifact.replace(/<span class="tok-[a-z]+">|<\/span>/g, ''), source);
  assert.equal(await readFile(page, 'utf8'), source);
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

test('stages the original bird without paper edges and hashes the favicon, CSS and JS', async t => {
  const dir = await fixture(t);
  const page = join(dir, 'index.html');
  const nested = join(dir, 'docs', 'index.html');
  const assets = join(dir, 'assets');
  const source = '<link rel="stylesheet" href="./assets/mikasa.css"><script defer src="./assets/mikasa.js?v=old"></script><link rel="icon" href="./assets/mikasa-bird.png" type="image/png"><img src="./assets/mikasa-bird.png" alt="">';
  await writeFile(page, source);
  await writeFile(nested, '<main id="start"><link type="image/png" href="../assets/mikasa-bird.png?v=old" rel="icon"></main>');
  await writeFile(join(dir, '404.html'), '<link rel="icon" href="/mikasa/assets/mikasa-bird.png" type="image/png">');
  await writeFile(join(assets, 'mikasa.css'), 'body { color: white }');
  await writeFile(join(assets, 'mikasa.js'), 'void "new behavior";');
  for (const name of ['mikasa-bird.png', 'mikasa-bird-mask.svg']) {
    await cp(new URL(`./assets/${name}`, import.meta.url), join(assets, name));
  }
  const out = join(dir, 'branded');
  const result = run(dir, '--out', out);
  assert.equal(result.status, 0, result.stderr);
  const artifact = await readFile(join(out, 'index.html'), 'utf8');
  const nestedArtifact = await readFile(join(out, 'docs', 'index.html'), 'utf8');
  const missingArtifact = await readFile(join(out, '404.html'), 'utf8');
  assert.match(artifact, /mikasa\.css\?v=[a-f0-9]{10}/);
  assert.match(artifact, /mikasa\.js\?v=[a-f0-9]{10}/);
  assert.doesNotMatch(artifact, /\?v=old|rel="icon"[^>]*image\/png/);
  const logo = artifact.match(/(mikasa-bird-web-[a-f0-9]{10}\.svg)/)?.[1];
  const favicon = artifact.match(/(mikasa-bird-web-[a-f0-9]{10}\.svg#tab-icon)/)?.[1];
  assert.ok(logo && favicon);
  assert.equal(favicon, logo + "#tab-icon");
  assert.ok(nestedArtifact.includes('../assets/' + favicon));
  assert.ok(missingArtifact.includes('/mikasa/assets/' + favicon));
  assert.match(artifact, /type="image\/svg\+xml" sizes="any"/);
  const logoSvg = await readFile(join(out, 'assets', logo), 'utf8');
  assert.match(logoSvg, /<clipPath id="bird">/);
  assert.match(logoSvg, /<mask id="matte"/);
  assert.match(logoSvg, /fill="#fff" stroke="#000" stroke-width="2\.5"/);
  assert.match(logoSvg, /<rect x="773" y="457"/);
  assert.match(logoSvg, /<view id="tab-icon" viewBox="126 70 804 804"\/>/);
  const embedded = logoSvg.match(/data:image\/png;base64,([^"]+)/)?.[1];
  assert.deepEqual(Buffer.from(embedded, 'base64'), await readFile(join(assets, 'mikasa-bird.png')));
  assert.equal(await readFile(page, 'utf8'), source);
});

test('ships MocidaUI and its runtime for the landing page and nested guides', async t => {
  const dir = await fixture(t);
  await cp(new URL('./assets/', import.meta.url), join(dir, 'assets'), { recursive: true });
  await writeFile(join(dir, 'index.html'), '<head></head><img src="./assets/mikasa-bird.png"><a href="https://liy77.github.io/mocida/">Mocida</a>');
  await writeFile(join(dir, 'docs', 'index.html'), '<head></head><main></main>');
  const out = join(dir, 'interactive');
  const result = run(dir, '--out', out);
  assert.equal(result.status, 0, result.stderr);
  for (const page of ['index.html', 'docs/index.html']) {
    assert.match(await readFile(join(out, page), 'utf8'),
      /<script type="module" src="\/mikasa\/assets\/interface\.js\?v=[a-f0-9]{10}"><\/script>/);
  }
  const assets = join(out, 'assets');
  assert.match(await readFile(join(assets, 'mikasa.mui'), 'utf8'), /view Mikasa\(\)/);
  for (const name of ['host.js', 'gpu.js', 'graphics.js', 'painter.js', 'mui-web.js', 'LICENSE.md', 'Rune-MIT.txt']) {
    assert.ok((await readFile(join(assets, 'mocida', name))).length, name);
  }
  assert.ok(WebAssembly.validate(await readFile(join(assets, 'mocida', 'mui_web.wasm'))));
});


test('invalidates the complete asset graph when only the animated mesh changes', async t => {
  const dir = await fixture(t);
  const assets=join(dir,'assets');
  await cp(new URL('./assets/', import.meta.url),assets,{recursive:true});
  await writeFile(join(dir,'index.html'),'<head></head><img src="./assets/mikasa-bird.png"><img src="./assets/dove.webp"><link href="./assets/mikasa.css" rel="stylesheet">');
  await writeFile(join(dir,'docs','index.html'),'<head><link href="docs.css" rel="stylesheet"></head><main></main>');
  await writeFile(join(dir,'docs','docs.css'),'.breadcrumbs li { margin: 0; }');
  const first=join(dir,'first');
  const second=join(dir,'second');
  assert.equal(run(dir,'--out',first).status,0);
  await writeFile(join(assets,'flight.bin'),Buffer.from('changed mesh only'));
  assert.equal(run(dir,'--out',second).status,0);
  const stamps=[];
  for (const out of [first,second]) {
    const page=await readFile(join(out,'index.html'),'utf8');
    const version=page.match(/interface\.js\?v=([0-9a-f]{10})/)?.[1];
    assert.ok(version);
    assert.ok((await readFile(join(out,'docs','index.html'),'utf8')).includes('docs.css?v='+version));
    stamps.push(version);
    for (const path of ['dove.webp','mikasa.css']) assert.ok(page.includes(path+'?v='+version));
    for (const [file,refs] of [
      ['interface.js',['dove.js','mocida/host.js','mikasa.mui','flight.webp']],
      ['dove.js',['flight.bin']],
      ['mocida/host.js',['mui-web.js','gpu.js','graphics.js']],
      ['mocida/mui-web.js',['mui_web.wasm']],
      ['mocida/graphics.js',['painter.js']],
      ['mikasa.css',['rust-logo.svg','mikasa-bird-mask.svg']]
    ]) {
      const source=await readFile(join(out,'assets',file),'utf8');
      for (const ref of refs) assert.ok(source.includes(ref+'?v='+version),file+': '+ref);
    }
  }
  assert.notEqual(...stamps);
});
