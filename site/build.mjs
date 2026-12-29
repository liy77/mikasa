import { renderAsmPlayground } from './asm-playground.mjs';
// Copy only the public site into an isolated GitHub Pages artifact.
import { execFileSync } from 'node:child_process';
import { cp, lstat, mkdir, mkdtemp, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { tmpdir } from 'node:os';
import { dirname, extname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { renderDocumentationCode } from './highlight.mjs';
import { renderReferences } from './reference.mjs';
import { renderCliBenchmarkPages } from './cli-benchmarks.mjs';
import { renderImagePlayground } from './image-playground.mjs';
import { renderEffectPlayground } from './effect-playground.mjs';
import { renderUIKitPlayground } from './uikit-playground.mjs';
import { renderSocialPreviews, englishAliases } from './social-preview.mjs';
import { renderRecordedExamples } from './doc-examples.mjs';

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
      // The explicitly linked Mocida site shares our Pages origin.
      if (attribute === 'href' && raw.startsWith('https://liy77.github.io/mocida/')
          && url.pathname.startsWith('/mocida/')) continue;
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
  const files = (await list(stage)).filter(file => extname(file) === '.html');
  await Promise.all(files.map(async file => {
    const html = await readFile(file, 'utf8');
    if (!/<pre\b/i.test(html)) return;
    let rendered;
    try {
      rendered = renderDocumentationCode(html, { requireLanguage: relative(stage, file).split(sep).includes('docs') });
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
  // Preserve the original art and use its contour to knock out only the
  // paper-colored fringe. A 2.5-unit stroke cuts 1.25 source pixels inside
  // the existing 1024-unit contour; the white plumage stays opaque.
  const art = `  <defs>
    <path id="silhouette" d="${path}"/>
    <clipPath id="bird"><use xlink:href="#silhouette"/></clipPath>
    <mask id="matte" maskUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024" style="mask-type:luminance">
      <use xlink:href="#silhouette" fill="#fff" stroke="#000" stroke-width="2.5" stroke-linejoin="round"/>
    </mask>
    <linearGradient id="cheek" x1="0" y1="0" x2="0" y2="1" gradientUnits="objectBoundingBox">
      <stop stop-color="#fefdfd"/><stop offset="1" stop-color="#fbfbfb"/>
    </linearGradient>
  </defs>
  <g clip-path="url(#bird)" mask="url(#matte)">
    <image width="1024" height="1024" xlink:href="data:image/png;base64,${png.toString('base64')}"/>
    <rect x="773" y="457" width="42" height="38" rx="5" fill="url(#cheek)"/>
  </g>`;
  // Crop to the same bird at favicon sizes while retaining the original
  // root viewport for the page logo. The #tab-icon view shares the SVG
  // payload and has no background or other artwork.
  const logoSvg = `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1024" height="1024" viewBox="0 0 1024 1024">
  <view id="tab-icon" viewBox="126 70 804 804"/>
${art}
</svg>
`;
  const digest = value => createHash('sha256').update(value).digest('hex').slice(0, 10);
  const logo = `mikasa-bird-web-${digest(logoSvg)}.svg`;
  const favicon = logo + '#tab-icon';
  const ui = (await readdir(assets)).includes('interface.js');
  const uiVersion = ui ? digest(await readFile(join(assets, 'interface.js'))) : null;
  const cssVersion = digest(await readFile(join(assets, 'mikasa.css')));
  const jsVersion = pages.some(({ html }) => /\bsrc=["'][^"']*\/mikasa\.js(?:\?[^"']*)?["']/.test(html))
    ? digest(await readFile(join(assets, 'mikasa.js')))
    : null;
  await writeFile(join(assets, logo), logoSvg, { flag: 'wx' });
  await Promise.all(pages.map(async ({ file, html }) => {
    const sourcePage = ui ? html.replace('</head>',
      `  <script type="module" src="/mikasa/assets/interface.js?v=${uiVersion}"></script>\n</head>`) : html;
    const rendered = sourcePage.replace(original, (_, start, prefix = '') => start + prefix + logo)
      .replace(/<link\b[^>]*>/gi, tag => {
        if (!/\brel=["'](?:shortcut )?icon["']/i.test(tag)
            || !/\bhref=["'][^"']*mikasa-bird\.png(?:\?[^"']*)?["']/i.test(tag)) return tag;
        const next = tag
          .replace(/(\bhref=["'])([^"']*\/)?mikasa-bird\.png(?:\?[^"']*)?(?=["'])/i,
            (_, start, prefix = '') => start + prefix + favicon)
          .replace(/\btype=(["'])image\/png\1/i, 'type=$1image/svg+xml$1');
        return /\bsizes=/.test(next) ? next : next.replace(/\/?>$/, ' sizes="any">');
      })
      .replace(/(href=["'][^"']*\/mikasa\.css)(?:\?[^"']*)?(?=["'])/g, `$1?v=${cssVersion}`)
      .replace(/(src=["'][^"']*\/mikasa\.js)(?:\?[^"']*)?(?=["'])/g, `$1?v=${jsVersion}`);
    if (rendered !== html) await writeFile(file, rendered);
  }));
}

// Use one deterministic release stamp for the entire asset dependency graph.
// Hashing only interface.js misses changes to its imports, meshes, textures
// and fallback atlas. Stable paths still support old links but newly loaded
// pages always fetch a consistent set of resources.
async function stampAssetGraph(stage) {
  const assets = join(stage, 'assets');
  // The shared breadcrumb / guide stylesheet lives alongside authored docs,
  // but must invalidate with the rest of the site's styling.
  const docsCss = join(stage, 'docs', 'docs.css');
  const files = await list(assets);
  if ((await readdir(join(stage, 'docs'))).includes('docs.css')) files.push(docsCss);
  files.sort();
  const paths = new Set(files.map(file => relative(stage, file).split(sep).join('/')));
  const hash = createHash('sha256');
  for (const file of files) {
    const name = relative(stage, file).split(sep).join('/');
    const bytes = await readFile(file);
    hash.update(name).update('\0').update(String(bytes.length)).update('\0').update(bytes);
  }
  const version = hash.digest('hex').slice(0, 10);
  const stamp = (raw, sourceFile) => {
    if (/^(?:[a-z][a-z0-9+.-]*:|\/\/|#)/i.test(raw)) return raw;
    const sourcePath = relative(stage, sourceFile).split(sep).join('/');
    const url = new URL(raw, new URL(sourcePath, project));
    const target = url.pathname.startsWith('/mikasa/') ? decodeURIComponent(url.pathname.slice(8)) : '';
    if (!paths.has(target) || /mikasa-bird-web-[a-f0-9]{10}\.svg$/.test(target)) return raw;
    const [pathAndQuery, fragment] = raw.split('#', 2);
    const [assetPath, query] = pathAndQuery.split('?', 2);
    const params = new URLSearchParams(query);
    params.set('v', version);
    return assetPath+'?'+params+(fragment===undefined?'':'#'+fragment);
  };
  for (const file of files) {
    if (!['.js','.css'].includes(extname(file))) continue;
    const source = await readFile(file,'utf8');
    const result = extname(file)==='.js'
      ? source.replace(/(\b(?:from|import)\s*)(['"])(\.{1,2}\/[^'"]+)\2/g,
          (_,lead,q,path)=>lead+q+stamp(path,file)+q)
        .replace(/(\bnew URL\(\s*)(['"])([^'"]+)\2(\s*,\s*import\.meta\.url\s*\))/g,
          (_,lead,q,path,tail)=>lead+q+stamp(path,file)+q+tail)
      : source.replace(/(\burl\(\s*)(['"]?)([^'"()\s]+)\2(\s*\))/g,
          (_,lead,q,path,tail)=>lead+q+stamp(path,file)+q+tail);
    if (result!==source) await writeFile(file,result);
  }
  const pages = (await list(stage)).filter(file=>extname(file)==='.html');
  for (const file of pages) {
    const source=await readFile(file,'utf8');
    const result=source.replace(/(\s(?:src|href)=)(['"])([^'"]+)\2/gi,
      (_,lead,q,path)=>lead+q+stamp(path,file)+q);
    if (result!==source) await writeFile(file,result);
  }
}

const python = process.env.PYTHON || (process.platform === 'win32' ? 'py' : 'python3');
function compilePages(dir, ...args) {
  execFileSync(python, [join(source, 'document', 'pages.py'), dir, ...args], { stdio: 'inherit' });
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
  if ((await readFile(join(stage,"docs/index.html"),"utf8")).includes("data-reference-nav")) await renderReferences(source, stage);
  const hasViews = (await readdir(source)).includes('views');
  if (hasViews) compilePages(stage, '--home');
  await renderCliBenchmarkPages(source, stage);
  await renderImagePlayground(stage);
  await renderEffectPlayground(stage);
  await renderUIKitPlayground(stage);
  await renderAsmPlayground(stage);
  if (hasViews) await renderRecordedExamples(source,stage);
  await highlightDocs(stage);
  await renderWebBrand(stage);
  if (hasViews) {
    compilePages(stage);
    execFileSync(python, [join(source, 'document', 'search_index.py'), stage], { stdio: 'inherit' });
    await renderSocialPreviews(stage);
  }
  await stampAssetGraph(stage);
  await writeFile(join(stage, '.nojekyll'), '');
  const { pages, checked, paths } = await htmlLinks(stage);
  const urls = paths.filter(path => path !== "404.html" && !englishAliases.some(([alias])=>path===alias)).map(path =>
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
