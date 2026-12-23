// Serve a staged static artifact under the same subpath as GitHub Pages.
import { createServer } from 'node:http';
import { readFile, realpath, stat } from 'node:fs/promises';
import { extname, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const [rootArg, portArg, ...extra] = process.argv.slice(2);
if (extra.length || (portArg && (!/^\d+$/.test(portArg) || Number(portArg) > 65535))) {
  console.error('Usage: node site/preview.mjs [ARTIFACT_DIRECTORY] [PORT]');
  process.exit(2);
}
if (rootArg === '--help') {
  console.log('Usage: node site/preview.mjs [ARTIFACT_DIRECTORY] [PORT]');
  process.exit(0);
}
const directory = rootArg || fileURLToPath(new URL('./dist', import.meta.url));
let root;
try {
  root = await realpath(directory);
  if (!(await stat(resolve(root, 'index.html'))).isFile()) throw new Error('missing index');
} catch {
  console.error(`No built site at ${directory}. Run node site/build.mjs first.`);
  process.exit(1);
}
const mime = new Map(Object.entries({
  '.css': 'text/css; charset=utf-8', '.html': 'text/html; charset=utf-8',
  '.wasm': 'application/wasm', '.mui': 'text/plain; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8', '.svg': 'image/svg+xml',
  '.png': 'image/png', '.webp': 'image/webp', '.ico': 'image/x-icon',
  '.txt': 'text/plain; charset=utf-8', '.xml': 'application/xml; charset=utf-8',
}));
const prefix = '/mikasa/';
const server = createServer(async (req, res) => {
  function finish(code, type, body = '') {
    res.writeHead(code, { 'Content-Type': type, 'X-Content-Type-Options': 'nosniff', 'Cache-Control': 'no-store' });
    res.end(req.method === 'HEAD' ? undefined : body);
  }
  if (req.method !== 'GET' && req.method !== 'HEAD') {
    res.writeHead(405, { Allow: 'GET, HEAD' }).end();
    return;
  }
  try {
    const pathname = decodeURIComponent(new URL(req.url, 'http://local').pathname);
    if (pathname === '/' || pathname === '/mikasa') {
      res.writeHead(302, { Location: prefix }).end();
      return;
    }
    if (!pathname.startsWith(prefix)) throw new Error('not under prefix');
    const target = resolve(root, pathname.slice(prefix.length));
    const real = await realpath(target);
    if (real !== root && !real.startsWith(root + sep)) throw new Error('not under root');
    const directoryTarget = (await stat(real)).isDirectory();
    if (directoryTarget && !pathname.endsWith('/')) {
      res.writeHead(302, { Location: `${encodeURI(pathname)}/` }).end();
      return;
    }
    const file = directoryTarget ? await realpath(resolve(real, 'index.html')) : real;
    if (!file.startsWith(root + sep)) throw new Error('not under root');
    finish(200, mime.get(extname(file)) || 'application/octet-stream', await readFile(file));
  } catch {
    const fallback = await realpath(resolve(root, '404.html'))
      .then(file => file.startsWith(root + sep) ? readFile(file) : 'Not found')
      .catch(() => 'Not found');
    finish(404, 'text/html; charset=utf-8', fallback);
  }
});
server.listen(Number(portArg || 4173), '127.0.0.1', () => {
  console.log(`Preview: http://127.0.0.1:${server.address().port}${prefix}`);
});
