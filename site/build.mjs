// Copy only the public site into an isolated GitHub Pages artifact.
import { cp, lstat, mkdir, mkdtemp, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { tmpdir } from 'node:os';
import { dirname, extname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { renderDocumentationCode } from './highlight.mjs';

const source = dirname(fileURLToPath(import.meta.url));
const project = 'https://liy77.github.io/mikasa/';
const [command, value, ...extra] = process.argv.slice(2);
if (extra.length || (command === '--out' ? !value : value)
    || (command && !['--out', '--check', '--help'].includes(command))) {
  console.error('Usage: node site/build.mjs [--check | --out DIRECTORY]');
  process.exit(2);
}
if (command === '--help') {
  console.log('Usage: node site/build.mjs [--check | --out DIRECTORY]\nChecks internal links and stages only the public HTML, CSS, JS, and assets.');
  process.exit(0);
}

async function list(dir) {
  const found = [];
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const location = join(dir, entry.name);
    if (entry.isSymbolicLink()) throw new Error(`Symlink not allowed in Pages: ${location}`);
    if (entry.isDirectory()) found.push(...await list(location));
    else if (entry.isFile()) found.push(location);
    else throw new Error(`Unsupported Pages entry: ${location}`);
  }
  return found;
}

async function htmlLinks(dir) {
  const docs = new Map();
  const files = await list(dir);
  for (const file of files.filter(x => extname(x) === '.html')) {
    const path = relative(dir, file).split(sep).join('/');
    const html = await readFile(file, 'utf8');
    docs.set(path, { html, ids: new Set([...html.matchAll(/\sid=["']([^"'<>]+)["']/gi)].map(m => m[1])) });
  }
  const existing = new Set(files.map(f => relative(dir, f).split(sep).join('/')));
  const errors = [];
  let checked = 0;
  for (const [path, { html }] of docs) {
    const referring = new URL(path, project);
    for (const [, attribute, raw] of html.matchAll(/\s(href|src)=["']([^"'<>]+)["']/gi)) {
      if (/^(mailto:|tel:|data:)/i.test(raw)) continue;
      const url = new URL(raw.replaceAll('&amp;', '&'), referring);
      if (!['https:', 'http:'].includes(url.protocol)) {
        errors.push(`${path}: unsupported ${attribute} protocol: ${raw}`);
        continue;
      }
      if (url.origin !== referring.origin) continue;
      if (!url.pathname.startsWith('/mikasa/')) {
        errors.push(`${path}: escapes the /mikasa/ project path: ${raw}`);
        continue;
      }
      let target = decodeURIComponent(url.pathname.slice('/mikasa/'.length));
      if (!target || target.endsWith('/')) target += 'index.html';
      if (!existing.has(target)) errors.push(`${path}: broken link: ${raw}`);
      else if (url.hash && docs.has(target) && !docs.get(target).ids.has(decodeURIComponent(url.hash.slice(1)))) {
        errors.push(`${path}: missing page anchor: ${raw}`);
      }
      checked++;
    }
  }
  if (errors.length) throw new Error(errors.join('\n'));
  return { pages: docs.size, checked, paths: [...docs.keys()].sort() };
}

async function highlightDocs(stage) {
  const files = await list(join(stage, 'docs'));
  await Promise.all(files.filter(file => extname(file) === '.html').map(async file => {
    const html = await readFile(file, 'utf8');
    let rendered;
    try {
      rendered = renderDocumentationCode(html);
    } catch (error) {
      throw new Error(`${relative(stage, file)}: ${error.message}`, { cause: error });
    }
    if (rendered !== html) await writeFile(file, rendered);
  }));
}

async function renderWebBrand(stage) {
  const files = (await list(stage)).filter(file => extname(file) === '.html');
  const pages = await Promise.all(files.map(async file => ({ file, html: await readFile(file, 'utf8') })));
  const original = /(<img\b[^>]*\bsrc=["'])([^"']*\/)?mikasa-bird\.png(?=["'])/g;
  if (!pages.some(({ html }) => html.includes('mikasa-bird.png'))) return;
  const assets = join(stage, 'assets');
  const png = await readFile(join(assets, 'mikasa-bird.png'));
  const outline = await readFile(join(assets, 'mikasa-bird-mask.svg'), 'utf8');
  const path = /\sd="([MLZ0-9 .-]+)"/.exec(outline)?.[1];
  if (!path) throw new Error('Cannot read the Mikasa logo outline.');
  // Keep the original pixels in the web logo. Clip the paper backdrop and
  // cover only the X under the eye, leaving the eye and scarf untouched.
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs>
    <clipPath id="bird"><path d="${path}"/></clipPath>
    <linearGradient id="cheek" x1="0" y1="0" x2="0" y2="1" gradientUnits="objectBoundingBox">
      <stop stop-color="#fefdfd"/><stop offset="1" stop-color="#fbfbfb"/>
    </linearGradient>
  </defs>
  <g clip-path="url(#bird)">
    <image width="1024" height="1024" xlink:href="data:image/png;base64,${png.toString('base64')}"/>
    <rect x="773" y="457" width="42" height="38" rx="5" fill="url(#cheek)"/>
  </g>
</svg>
`;
  const digest = value => createHash('sha256').update(value).digest('hex').slice(0, 10);
  const logo = `mikasa-bird-web-${digest(svg)}.svg`;
  const cssVersion = digest(await readFile(join(assets, 'mikasa.css')));
  await writeFile(join(assets, logo), svg, { flag: 'wx' });
  await Promise.all(pages.map(async ({ file, html }) => {
    const rendered = html.replace(original, (_, start, prefix = '') => start + prefix + logo)
      .replace(/(href=["'][^"']*\/mikasa\.css)(?:\?[^"']*)?(?=["'])/g, `$1?v=${cssVersion}`);
    if (rendered !== html) await writeFile(file, rendered);
  }));
}

const stage = await mkdtemp(join(tmpdir(), 'mikasa-pages-'));
try {
  for (const item of ['index.html', '404.html', 'docs', 'assets']) {
    const from = join(source, item);
    const attributes = await lstat(from);
    if (attributes.isSymbolicLink()) throw new Error(`Symlink not allowed in Pages: ${from}`);
    if (attributes.isDirectory()) await list(from);
    await cp(from, join(stage, item), { recursive: true, errorOnExist: true, force: false });
  }
  await highlightDocs(stage);
  await renderWebBrand(stage);
  await writeFile(join(stage, '.nojekyll'), '');
  const { pages, checked, paths } = await htmlLinks(stage);
  const urls = paths.filter(path => path !== "404.html").map(path =>
    `  <url><loc>${new URL(path.replace(/(^|\/)index\.html$/, "$1"), project)}</loc></url>`);
  await writeFile(join(stage, "sitemap.xml"), [
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
    "<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">",
    ...urls, "</urlset>", "",
  ].join("\n"));
  console.log(`Validated ${pages} HTML pages and ${checked} internal links for /mikasa/.`);
  if (command !== '--check') {
    const out = resolve(value || join(source, 'dist'));
    await mkdir(out);
    for (const item of await readdir(stage)) {
      await cp(join(stage, item), join(out, item), { recursive: true, errorOnExist: true, force: false });
    }
    console.log(`GitHub Pages artifact: ${out}`);
  }
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
} finally {
  await rm(stage, { recursive: true, force: true });
}
