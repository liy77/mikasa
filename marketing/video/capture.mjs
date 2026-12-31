// Captura video.html quadro a quadro pelo protocolo do Edge.
//   node capture.mjs <pasta> still 1.5,9,19        -> stills-<t>.png
//   node capture.mjs <pasta> video <saida.mp4>
import { spawn } from 'node:child_process';
import { writeFileSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const [dir, mode, arg] = process.argv.slice(2);
const profile = join(dir, 'edge-video');
rmSync(profile, { recursive: true, force: true });
const edge = spawn('C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', [
  '--headless=new', '--remote-debugging-port=0', '--hide-scrollbars', '--force-device-scale-factor=1',
  '--window-size=1920,1080', `--user-data-dir=${profile}`, 'about:blank',
], { stdio: 'ignore' });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

try {
  let port;
  for (let i = 0; i < 100 && !port; i++) {
    await sleep(100);
    try { port = readFileSync(join(profile, 'DevToolsActivePort'), 'utf8').split('\n')[0]; } catch {}
  }
  const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const ws = new WebSocket(pages.find((p) => p.type === 'page').webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  let id = 0;
  const waiting = new Map();
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (!m.id) return;
    const [ok, fail] = waiting.get(m.id); waiting.delete(m.id);
    m.error ? fail(Error(m.error.message)) : ok(m.result);
  };
  const call = (method, params = {}) => new Promise((ok, fail) => { waiting.set(++id, [ok, fail]); ws.send(JSON.stringify({ id, method, params })); });
  const run = async (expression) => {
    const r = await call('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
  await call('Page.enable');
  await call('Emulation.setDeviceMetricsOverride', { width: 1920, height: 1080, deviceScaleFactor: 1, mobile: false });
  await call('Page.navigate', { url: pathToFileURL(join(dir, 'video.html')).href });
  for (let i = 0; i < 100; i++) { await sleep(100); if (await run("document.readyState==='complete'&&typeof render==='function'")) break; }
  await run("document.fonts.ready.then(()=>Promise.all([...document.images].map(i=>i.decode()))).then(()=>{const i=new Image();i.src=getComputedStyle(document.querySelector('.dove')).backgroundImage.slice(5,-2);return i.decode()})");
  const shot = async (t, format) => {
    await run(`render(${t});new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))`);
    const r = await call('Page.captureScreenshot', format === 'png' ? { format } : { format, quality: 96 });
    return Buffer.from(r.data, 'base64');
  };
  if (mode === 'still') {
    for (const t of arg.split(',')) writeFileSync(join(dir, `still-${t}.png`), await shot(+t, 'png'));
  } else {
    const fps = 30, frames = 48 * fps;
    const ff = spawn('ffmpeg', ['-y', '-loglevel', 'error', '-f', 'image2pipe', '-framerate', String(fps), '-c:v', 'mjpeg', '-i', 'pipe:0',
      '-i', join(dir, 'soundtrack.wav'), '-vf', 'scale=in_range=full:out_range=tv,format=yuv420p', '-c:v', 'libx264', '-preset', 'slow', '-crf', '20',
      '-af', 'loudnorm=I=-16:TP=-1.5', '-ar', '48000', '-c:a', 'aac', '-b:a', '160k', '-movflags', '+faststart', '-shortest', arg], { stdio: ['pipe', 'inherit', 'inherit'] });
    const done = new Promise((r, j) => ff.on('close', (c) => (c ? j(Error('ffmpeg ' + c)) : r())));
    for (let f = 0; f < frames; f++) {
      if (!ff.stdin.write(await shot(f / fps, 'jpeg'))) await new Promise((r) => ff.stdin.once('drain', r));
    }
    ff.stdin.end();
    await done;
  }
  ws.close();
  console.log('pronto');
} finally {
  edge.kill();
}
