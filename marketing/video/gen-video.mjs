// Uso: PYTHON=py node site/build.mjs --out DIR/dist ; node marketing/video/gen-video.mjs DIR ;
// node marketing/video/capture.mjs DIR video marketing/mikasa-promo.mp4  (o nome do logo em dist muda com o logo)
// Monta video.html (animação determinística, render(t)) e soundtrack.wav
// (trilha original sintetizada). Os números vêm dos recibos em docs/benchmarks.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const repo = 'C:/Users/hcsbr/Projects/mikasa';
const scratch = process.argv[2];
const { formatBytes } = await import(pathToFileURL(join(repo, 'site/cli-benchmarks.mjs')));
const read = (name) => JSON.parse(readFileSync(join(repo, 'docs/benchmarks', name), 'utf8'));
const need = (v, what) => { if (v === undefined || v === null) throw Error('faltou ' + what); return v; };
const n = (v, d = 2) => v.toLocaleString('en-US', { minimumFractionDigits: d, maximumFractionDigits: d });
const size = (b) => formatBytes(need(b, 'tamanho'), false);
const hash = (h) => h.slice(0, 8);

// ---- dados
const native = read('native-four-sized-3681fc9-2026-12-25.json').cases.recurrence;
const compile = [['mikasa', 'Mikasa'], ['c', 'C23 · GCC -O3'], ['rust', 'Rust (opt-level 3)'], ['blood', 'Blood']].map(([k, label]) => ({
  label, value: native.timings.compile[k].median_us / 1000,
  bytes: native.executable_size_bytes[k].samples[0], sha: native.executable_size_bytes[k].sha256[0],
}));
const cli = read('cli-tools-standalone-2026-12-30.json');
const results = (id) => cli.workloads.find((w) => w.id === id).results;
const row = (r, label) => ({ label, value: r.median_ms, bytes: need(r.binary_size_bytes, r.tool), sha: r.binary_sha256 });
const workload = (id, names) => Object.entries(names).map(([k, label]) => row(need(results(id).find((r) => r.tool === k), k), label));
const rank = (rows) => [rows[0], ...rows.slice(1).sort((a, b) => a.value - b.value)];
const json = rank(workload('json-project', { mikasa_tools: 'mikasa-tools', jq: 'jq 1.8.2', bjq: 'Blood bjq' }));
const awk = rank(workload('awk-fields', { mikasa_tools: 'mikasa-tools', gawk: 'GNU awk 5.3.2', bawk: 'Blood bawk' }));
const grep = rank(workload('literal-search', { mikasa_tools: 'mikasa-tools', grep: 'GNU grep 3.12', bgrep: 'Blood bgrep', ripgrep: 'ripgrep' }));
const full = results('json-project').find((r) => r.tool === 'mikasa').binary_size_bytes;
const sdk = read('native-sdk-size-2026-12-30.json').builds;
const built = (features) => need(sdk.find((b) => b.tool === 'mikasa' && b.profile === 'strip' && b.features === features), features).bytes;
const cut = Math.round(100 * (1 - built('none') / built('default')));
const cov = read('native-aot-coverage-2026-12-30.json');
const h2 = read('http2-2026-12-30.json');
const http2 = h2.cases['64'].median_ns;
const cpu = (k) => { const s = h2.cases['64'].runs[k].map((r) => r.process_cpu_ns).sort((x, y) => x - y); return s[(s.length - 1) / 2]; };
const cpuRatio = cpu('Mikasa Native AOT') / cpu('C libcurl');
const less = Math.round(100 * (1 - http2['Mikasa Native AOT'] / http2['C libcurl']));
if (less <= 0) throw Error('HTTP/2 mudou');
const hrow = (k, label) => ({ label, value: http2[k] / 1000, bytes: h2.executables[k].bytes, sha: h2.executables[k].sha256 });
const http = rank([hrow('Mikasa Native AOT', 'Mikasa AOT'), hrow('Mikasa Astra VM', 'Mikasa VM'), hrow('C libcurl', 'C libcurl'), hrow('Mikasa Precise', 'Mikasa Precise')]);

const jq = json.find((r) => r.label.startsWith('jq'));
const gawk = awk.find((r) => r.label.startsWith('GNU'));
const xRust = Math.round(compile[2].value / compile[0].value);
const xC = Math.round(compile[1].value / compile[0].value);
const xJq = jq.value / json[0].value;
const xGrep = grep.find((r) => r.label.startsWith('GNU')).value / grep[0].value;
const xAwk = gawk.value / awk[0].value;

const data = (p, mime) => `data:${mime};base64,` + readFileSync(join(repo, p)).toString('base64');
const flight = data('site/assets/flight.webp', 'image/webp');
// O mesmo logo transparente que o build do site gera a partir do mikasa-bird.png.
const logo = `data:image/svg+xml;base64,` + readFileSync(join(scratch, 'dist/assets/mikasa-bird-web-46b504ac21.svg')).toString('base64');
const dash = data('site/assets/uikit-dashboard.png', 'image/png');

// Lado do quadrado proporcional à área (bytes).
const rustSide = 420;
const mySide = rustSide * Math.sqrt(compile[0].bytes / compile[2].bytes);

const toolCard = (id, head, rows, foot, unit = 'ms') => {
  const max = Math.max(...rows.map((r) => r.value));
  return `<div class="tool${rows.length > 3 ? ' dense' : ''}" id="${id}"><h3>${head}</h3>
${rows.map((r, i) => `<div class="tr${i ? '' : ' me'}"><div class="tl"><span>${r.label}</span><em>${n(r.value, 1)} ${unit}</em></div><div class="tt"><i data-w="${r.value / max * 100}"></i></div><small>binary ${size(r.bytes)} · ${hash(r.sha)}</small></div>`).join('')}
<p>${foot}</p></div>`;
};

const code = [
  ['c', '// Checked effects and compile-time evaluation'],
  ['', '<b>#[needs()]</b>'],
  ['', '<k>func</k> <y>int</y> answer() {'],
  ['', '    <k>return</k> <k>comptime</k>(<s>6</s> * <s>7</s>)'],
  ['', '}'],
  ['', ''],
  ['', '<b>#[needs(io)]</b>'],
  ['', '<k>func</k> main() {'],
  ['', '    println(answer())'],
  ['', '}'],
];

const chips = ['HTTP/1.1 · 2 · 3', 'QUIC', 'WebSocket', 'MQTT', 'Pub/Sub', 'TCP · UDP · TLS', 'SQLite', 'Postgres', 'JSON · XML · TOML', 'ZIP · zlib', 'Crypto', 'PDF', 'Images', 'Native UI', 'C FFI', 'Node-API', 'JavaScript / TS', 'Cargo crates'];

const html = `<!doctype html><html lang="en"><head><meta charset="utf-8"><style>
@font-face{font-family:G;src:url(${data('site/assets/geist-latin-wght-normal.woff2', 'font/woff2')});font-weight:100 900}
@font-face{font-family:M;src:url(${data('site/assets/geist-mono-latin-wght-normal.woff2', 'font/woff2')});font-weight:100 900}
*{box-sizing:border-box;margin:0;padding:0}
html,body{width:1920px;height:1080px;overflow:hidden;background:#090909;color:#f4f4f4;font-family:G}
#bg{position:absolute;inset:-100px;background:linear-gradient(#ffffff08 1px,transparent 1px) 0 0/80px 80px,linear-gradient(90deg,#ffffff08 1px,transparent 1px) 0 0/80px 80px}
#glow{position:absolute;width:1400px;height:1400px;border-radius:50%;background:radial-gradient(circle,#e23b4c2e,transparent 62%)}
.scene{position:absolute;inset:0;padding:90px 120px;opacity:0;visibility:hidden}
.kicker{font:600 28px M;letter-spacing:.16em;text-transform:uppercase;color:#ff5a6a}
.kicker::before{content:"";display:inline-block;width:14px;height:14px;border-radius:50%;background:#e23b4c;margin-right:18px;box-shadow:0 0 18px #e23b4c}
h1{font-size:150px;line-height:1.02;letter-spacing:-.045em;font-weight:750}
h2{font-size:84px;line-height:1.08;letter-spacing:-.035em;margin-top:22px}
.red{color:#ff5a6a}
.mono{font-family:M}
.foot{position:absolute;left:120px;right:120px;bottom:52px;font:400 22px/1.6 M;color:#8f8f8f}
.dove{position:absolute;width:640px;height:480px;background:url(${flight}) 0 0/600% 600% no-repeat}
/* intro */
#s1 .txt{position:absolute;left:120px;top:250px}
#s1 h1 span{display:block}
.brand{display:flex;align-items:center;gap:28px;font-size:56px;font-weight:700;letter-spacing:-.02em;margin-bottom:56px}
.brand img{width:110px;height:110px}
/* code */
.editor{position:absolute;left:120px;top:300px;width:1140px;height:640px;background:#121212;border:2px solid #2a2a2a;border-radius:22px;overflow:hidden}
.editor header{height:70px;border-bottom:2px solid #2a2a2a;font:500 26px M;color:#9a9a9a;padding:19px 34px}
.editor pre{padding:30px 40px;font:400 34px/1.52 M;white-space:pre}
.editor .line{height:52px;overflow:hidden}
.c{color:#7b7b7b}pre b{font-weight:400;color:#d7b48a}pre k{color:#ff7a88}pre y{color:#7dd3fc}pre s{color:#b6e3a8;text-decoration:none}
.term{position:absolute;left:1310px;top:300px;width:490px;height:640px;background:#050505;border:2px solid #2a2a2a;border-radius:22px;padding:34px;font:400 29px/1.7 M;color:#cfcfcf}
.term .out{font-size:170px;font-weight:700;color:#ff5a6a;line-height:1.3;text-align:center;margin-top:30px}
.caret{display:inline-block;width:16px;height:34px;background:#ff5a6a;vertical-align:-5px}
/* race */
.race{position:absolute;left:120px;right:120px;top:330px}
.row{display:grid;grid-template-columns:430px 1fr 300px;gap:30px;align-items:center;height:128px;border-bottom:1px solid #222}
.row .who{font:600 38px M;color:#a8a8a8}.row .who small{display:block;font:400 23px M;color:#7d7d7d;margin-top:6px}
.row .track{height:46px}.row .track i{display:block;height:100%;width:0;background:#5c5c5c;border-radius:0 8px 8px 0}
.row .ms{font:600 44px M;text-align:right;color:#a8a8a8}
.row.me .who,.row.me .ms{color:#ff5a6a}.row.me .track i{background:#e23b4c}
.verdict{position:absolute;right:120px;top:100px;text-align:right}
.verdict strong{display:block;font-size:150px;line-height:1;color:#ff5a6a;letter-spacing:-.04em}
.verdict span{font-size:34px;color:#bbb}
/* size */
.sq{position:absolute;bottom:200px;background:#5c5c5c;border-radius:6px}
.sq.me{background:#ff5a6a}
.tag{position:absolute;font:600 40px M}
.tag small{display:block;font:400 25px M;color:#8f8f8f;margin-top:8px}
/* tools */
.tools{position:absolute;left:70px;right:70px;top:290px;display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:24px}
.tool{background:#121212;border:2px solid #262626;border-radius:22px;padding:30px 24px 24px;height:730px}
.tool h3{font-size:38px;letter-spacing:-.02em;line-height:1.15;height:150px}
.tool h3 span{display:block;color:#ff5a6a}
.tr{margin-bottom:24px;font:600 22px M;color:#a8a8a8}
.tl{display:flex;justify-content:space-between;gap:8px;white-space:nowrap}.tl em{font-style:normal}
.tt{height:22px;margin:12px 0 8px}.tt i{display:block;height:100%;width:0;background:#5c5c5c;border-radius:0 5px 5px 0}
.tr small{font:400 18px M;color:#777;white-space:nowrap}
.tr.me{color:#ff5a6a}.tr.me .tt i{background:#e23b4c}
.dense .tr{margin-bottom:14px}.dense .tt{height:16px;margin:8px 0 4px}.dense .tr small{font-size:18px}
.tool p{font:400 19px/1.45 M;color:#8a8a8a;margin-top:6px}
/* batteries */
.chips{position:absolute;left:120px;top:330px;width:940px;display:flex;flex-wrap:wrap;gap:22px}
.chip{font:500 34px M;padding:20px 30px;border:2px solid #333;border-radius:14px;background:#131313}
.shot{position:absolute;right:120px;top:250px;width:700px;border-radius:22px;border:2px solid #333;box-shadow:0 30px 90px #000c}
/* honest */
.lose{position:absolute;left:120px;right:120px;top:340px;display:grid;grid-template-columns:repeat(3,1fr);gap:36px}
.lose div{border-top:5px solid #444;padding-top:30px}
.lose h3{font-size:46px;margin-bottom:30px}
.lose p{font-size:37px;line-height:1.45;color:#b5b5b5}
/* cta */
#s8{text-align:center}
#s8 h1{margin-top:380px;font-size:132px}
.url{display:inline-block;font:600 46px M;border-radius:16px;padding:24px 46px;margin-top:52px;background:#e23b4c;color:#090909}
.url2{font:500 34px M;color:#bbb;margin-top:34px}
</style></head><body>
<div id="bg"></div><div id="glow"></div>

<section class="scene" id="s1">
  <div class="txt">
    <div class="brand"><img src="${logo}" alt="">Mikasa</div>
    <h1><span id="h1a">Write less.</span><span id="h1b" class="red">Run on the metal.</span></h1>
    <p id="s1p" style="font-size:40px;color:#b5b5b5;margin-top:48px">A programming language that compiles straight to machine code.</p>
  </div>
  <div class="dove" id="dove1"></div>
</section>

<section class="scene" id="s2">
  <p class="kicker">The language</p>
  <h2>Small syntax. <span class="red">Real native binaries.</span></h2>
  <div class="editor"><header>main.mika</header><pre>${code.map(([c, l]) => `<div class="line ${c}">${l}</div>`).join('')}</pre></div>
  <div class="term"><div id="cmd"></div><div class="out" id="out">42</div><div id="note" style="color:#8f8f8f;font-size:25px;margin-top:40px;line-height:1.6">Computed while compiling.<br>No LLVM. No external linker.</div></div>
</section>

<section class="scene" id="s3">
  <p class="kicker">Compile time</p>
  <h2>Ready, set… <span class="red">done.</span></h2>
  <div class="verdict" id="v3"><strong>${xRust}×</strong><span>faster than Rust · ${xC}× faster than C</span></div>
  <div class="race">${compile.map((r, i) => `<div class="row${i ? '' : ' me'}"><div class="who">${r.label}<small>binary ${size(r.bytes)} · ${hash(r.sha)}</small></div><div class="track"><i></i></div><div class="ms">–</div></div>`).join('')}</div>
  <p class="foot">Same recurrence program, median of 12 samples, AMD EPYC 9V74, checked i64. Race replayed 25× slower.<br>Mikasa AOT default · gcc -std=c23 -O3 · rustc opt-level=3, overflow-checks, panic=abort · blood --release --opt 3 --lto off</p>
</section>

<section class="scene" id="s4">
  <p class="kicker">Executable size</p>
  <h2>The whole program: <span class="red">${compile[0].bytes} bytes.</span></h2>
  <p style="font-size:38px;color:#b5b5b5;margin-top:26px">Squares drawn to scale.</p>
  <div class="sq" id="sqr" style="left:1180px;width:${rustSide}px;height:${rustSide}px"></div>
  <div class="sq me" id="sqm" style="left:520px;width:${mySide.toFixed(2)}px;height:${mySide.toFixed(2)}px"></div>
  <div class="tag" style="left:360px;bottom:80px;color:#ff5a6a" id="tagm">Mikasa · ${compile[0].bytes} B<small>that dot in the circle</small></div>
  <div class="tag" style="left:1180px;bottom:80px" id="tagr">Rust · ${size(compile[2].bytes)}<small>same recurrence program</small></div>
  <svg id="ring" width="120" height="120" style="position:absolute;left:${(520 + mySide / 2 - 60).toFixed(1)}px;bottom:${(200 + mySide / 2 - 60).toFixed(1)}px"><circle cx="60" cy="60" r="44" fill="none" stroke="#ff5a6a" stroke-width="3"/></svg>
</section>

<section class="scene" id="s5">
  <p class="kicker">Tools and HTTP/2</p>
  <h2>jq, awk, grep and HTTP/2, <span class="red">already inside.</span></h2>
  <div class="tools">
  ${toolCard('t1', `54 MiB of JSON<span>${n(xJq, 1)}× faster than jq</span>`, json, `Ryzen 7 5700G (WSL2), ${cli.methodology.samples} samples, rev. ${cli.mikasa_revision.slice(0, 8)}. Up to 8 workers.`)}
  ${toolCard('t2', `AWK fields<span>${n(xAwk, 1)}× faster than gawk</span>`, awk, '10.56 MiB input, same run. Up to 4 workers.')}
  ${toolCard('t3', `Literal grep<span>${n(xGrep, 1)}× faster than grep</span>`, grep, '27 MiB log, same run. Up to 4 workers.')}
  ${toolCard('t4', `Local HTTP/2<span>${less}% less latency than libcurl</span>`, http, `64 B GET, ${h2.samples} rounds. AOT size is the host. Precise is generated Rust. C excludes libcurl.`, 'µs')}
  </div>
</section>

<section class="scene" id="s6">
  <p class="kicker">Batteries included</p>
  <h2>Just <span class="red mono">import … from @</span></h2>
  <div class="chips">${chips.map((c) => `<div class="chip">${c}</div>`).join('')}</div>
  <img class="shot" id="shot" src="${dash}" alt="">
  <p class="foot">Some libraries run through the service runtime (--services).</p>
</section>

<section class="scene" id="s7">
  <p class="kicker">No hidden fine print</p>
  <h2>We also show <span class="red">where we lose.</span></h2>
  <div class="lose">
    <div><h3>Not the smallest tool</h3><p>The full <span class="mono">mikasa</span> is ${size(full)}, ${cut}% less without the JIT and optional services. mikasa-tools is ${size(json[0].bytes)}. jq is ${size(jq.bytes)}.</p></div>
    <div><h3>Not the cheapest</h3><p>On local HTTP/2, AOT uses ${n(cpuRatio, 1)}× the CPU time of libcurl. Mikasa Precise is slower: ${n(http2['Mikasa Precise'] / 1000, 0)}&nbsp;µs vs ${n(http2['C libcurl'] / 1000, 0)}&nbsp;µs.</p></div>
    <div><h3>Still growing</h3><p>Native AOT builds ${cov.ok} of ${cov.total} examples in the repo. For the rest you get an error, never a silent backend switch.</p></div>
  </div>
  <p class="foot">Each number holds for the workload and machine measured. Raw data and full SHA-256 hashes are linked from the site.</p>
</section>

<section class="scene" id="s8">
  <div class="dove" id="dove8"></div>
  <h1>Don’t take our word.<br><span class="red">Try Mikasa.</span></h1>
  <div id="u1"><div class="url">github.com/liy77/mikasa</div></div>
  <div class="url2" id="u2">liy77.github.io/mikasa/docs/why</div>
</section>

<script>
const $=(s)=>document.querySelector(s), $$=(s)=>[...document.querySelectorAll(s)];
const clamp=(v)=>Math.max(0,Math.min(1,v));
const P=(t,a,d)=>clamp((t-a)/d);
const out=(p)=>1-Math.pow(1-p,3);
const back=(p)=>{const c=1.7;return 1+(c+1)*Math.pow(p-1,3)+c*Math.pow(p-1,2)};
const show=(el,p,dy=40)=>{el.style.opacity=out(p);el.style.transform='translateY('+(1-out(p))*dy+'px)'};
const scenes=[['#s1',0,5.5],['#s2',5.5,12],['#s3',12,20],['#s4',20,25],['#s5',25,32.5],['#s6',32.5,37.5],['#s7',37.5,42],['#s8',42,48]];
const ms=${JSON.stringify(compile.map((r) => r.value))};
const cmd='$ mikasa run main.mika';
function dove(el,t,x,y,scale){
  const f=Math.floor(t*30)%36, c=f%6, r=Math.floor(f/6);
  el.style.backgroundPosition=(c*20)+'% '+(r*20)+'%';
  el.style.left=x+'px';el.style.top=(y+Math.sin(t*5.2)*14)+'px';el.style.transform='scale('+scale+')';
}
window.render=(t)=>{
  $('#bg').style.transform='translate('+(-(t*9)%80)+'px,'+(-(t*5)%80)+'px)';
  $('#glow').style.left=(900+Math.sin(t*.35)*420)+'px';
  $('#glow').style.top=(-520+Math.cos(t*.27)*260)+'px';
  for(const [id,a,b] of scenes){
    const el=$(id), last=b===48;
    const o=Math.min(a===0?1:P(t,a,.3), last?1:1-P(t,b-.25,.25));
    const on=t>=a&&t<b;
    el.style.visibility=on?'visible':'hidden';
    el.style.opacity=on?o:0;
  }
  // 1
  show($('.brand'),P(t,.25,.6));show($('#h1a'),P(t,.8,.6),60);show($('#h1b'),P(t,1.7,.6),60);show($('#s1p'),P(t,2.9,.7));
  dove($('#dove1'),t,-700+out(P(t,0,2.6))*1760+Math.max(0,t-2.6)*22,70,1.15);
  // 2
  {const s=t-5.5;
   $$('#s2 .line').forEach((l,i)=>{const p=P(s,.3+i*.22,.35);l.style.opacity=p;l.style.transform='translateX('+(1-out(p))*-30+'px)'});
   const k=Math.floor(clamp((s-2.8)/1)*cmd.length);
   $('#cmd').innerHTML=cmd.slice(0,k)+(s<4.1?'<span class="caret"></span>':'');
   const p=P(s,4.1,.45);$('#out').style.opacity=clamp(p*2);$('#out').style.transform='scale('+(.4+.6*back(p))+')';
   show($('#note'),P(s,4.7,.6),20);}
  // 3
  {const real=Math.max(0,t-13.4)*1000/25;
   $$('#s3 .row').forEach((row,i)=>{show(row,P(t,12.2+i*.12,.4),24);
     const v=Math.min(real,ms[i]);
     row.querySelector('i').style.width=(v/ms[3]*100)+'%';
     row.querySelector('.ms').textContent=t<13.4?'–':v.toFixed(2)+' ms';});
   const p=P(t,18.1,.5);$('#v3').style.opacity=clamp(p*2);$('#v3').style.transform='scale('+(.6+.4*back(p))+')';}
  // 4
  {const s=t-20;
   const p=back(P(s,.5,.7));$('#sqr').style.transform='scale('+Math.max(0,p)+')';$('#sqr').style.transformOrigin='50% 100%';
   show($('#tagr'),P(s,1,.5));show($('#tagm'),P(s,1.9,.5));
   $('#sqm').style.opacity=P(s,1.7,.3);
   const q=P(s,2.1,.6), pulse=1+.12*Math.sin(Math.max(0,s-2.7)*6);
   $('#ring').style.opacity=q;$('#ring').style.transform='scale('+((3-2*out(q))*pulse)+')';}
  // 5
  {const s=t-25;
   ['#t1','#t2','#t3','#t4'].forEach((id,j)=>{const card=$(id);show(card,P(s,.3+j*.6,.55),60);
     card.querySelectorAll('.tt i').forEach((b,i)=>{b.style.width=(b.dataset.w*out(P(s,.7+j*.6+i*.12,.9)))+'%'});});}
  // 6
  {const s=t-32.5;
   $$('.chip').forEach((c,i)=>{const p=P(s,.25+i*.1,.35);c.style.opacity=clamp(p*2);c.style.transform='scale('+(.5+.5*back(p))+')'});
   const p=out(P(s,.9,.9));$('#shot').style.opacity=p;$('#shot').style.transform='translateX('+(1-p)*160+'px) rotate('+(-1.5*p)+'deg)';}
  // 7
  $$('.lose>div').forEach((d,i)=>show(d,P(t,38+i*.55,.55)));
  // 8
  {const s=t-42;
   dove($('#dove8'),t,640,-40+(1-out(P(s,0,1.2)))*-420,.92);
   show($('#s8 h1'),P(s,.5,.7),50);
   const p=P(s,1.6,.5);$('#u1').style.opacity=clamp(p*2);$('#u1').style.transform='scale('+(.7+.3*back(p))+')';
   show($('#u2'),P(s,2.3,.6),20);}
};
render(0);
</script></body></html>`;
writeFileSync(join(scratch, 'video.html'), html);

// ---- trilha original: 120 BPM, lá menor, 48 s
const SR = 44100, DUR = 48, N = SR * DUR;
const L = new Float32Array(N), R = new Float32Array(N);
const add = (at, dur, fn, pan = 0) => {
  const a = Math.floor(at * SR), len = Math.floor(dur * SR);
  for (let i = 0; i < len && a + i < N; i++) {
    const v = fn(i / SR);
    L[a + i] += v * (1 - Math.max(0, pan)); R[a + i] += v * (1 + Math.min(0, pan));
  }
};
let seed = 7;
const noise = () => { seed = (seed * 16807) % 2147483647; return seed / 1073741823.5 - 1; };
const hz = (m) => 440 * 2 ** ((m - 69) / 12);
const env = (t, dur, a = .01, r = .08) => Math.min(1, t / a) * Math.min(1, (dur - t) / r);
// Am F C G, um acorde a cada 4 s
const chords = [[57, 60, 64], [53, 57, 60], [55, 60, 64], [55, 59, 62]];
const roots = [33, 29, 36, 31];
for (let bar = 0; bar * 4 < DUR; bar++) {
  const at = bar * 4, c = chords[bar % 4];
  c.forEach((m, i) => {
    for (const [det, pan] of [[-.06, -.6], [.06, .6]]) add(at, 4, (t) => {
      const f = hz(m + det);
      return .028 * env(t, 4, .5, .6) * (Math.sin(2 * Math.PI * f * t) + .35 * Math.sin(4 * Math.PI * f * t + i));
    }, pan);
  });
}
for (let b = 0; b < DUR * 2; b++) {
  const at = b * .5, bar = Math.floor(at / 4), root = roots[bar % 4];
  const drums = at >= 5.5 && at < 45.5 && !(at >= 37.5 && at < 42);
  if (drums) {
    add(at, .28, (t) => .5 * Math.exp(-t * 14) * Math.sin(2 * Math.PI * (48 * t + 90 / 28 * (1 - Math.exp(-28 * t)))));
    add(at + .25, .06, (t) => .07 * Math.exp(-t * 80) * noise(), .3);
    if (b % 2) { let prev = 0; add(at, .18, (t) => { const x = noise(), y = x - prev; prev = x; return .11 * Math.exp(-t * 22) * y; }, -.15); }
  }
  // baixo em colcheias
  if (at >= 5.5 && at < 45.5) for (const off of [0, .25]) add(at + off, .22, (t) => {
    const f = hz(root + (off && b % 4 === 3 ? 12 : 0));
    return .16 * env(t, .22, .005, .05) * Math.tanh(2.2 * Math.sin(2 * Math.PI * f * t) + .5 * Math.sin(4 * Math.PI * f * t));
  });
  // arpejo
  if (at >= 12 && at < 45.5 && !(at >= 37.5 && at < 42)) for (const off of [0, .25]) {
    const c = chords[bar % 4], m = c[(b * 2 + (off ? 1 : 0)) % 3] + 12;
    add(at + off, .2, (t) => .045 * Math.exp(-t * 18) * (Math.sin(2 * Math.PI * hz(m) * t) + .5 * Math.sin(6 * Math.PI * hz(m) * t)), off ? .5 : -.5);
  }
}
// transições
for (const at of [5.5, 12, 20, 25, 32.5, 37.5, 42]) {
  let low = 0;
  add(at - .5, .75, (t) => { const k = t < .5 ? (t / .5) ** 3 : Math.exp(-(t - .5) * 14); low += (noise() - low) * (.04 + .35 * Math.min(1, t / .5)); return .28 * k * low; });
  add(at, .8, (t) => .22 * Math.exp(-t * 6) * Math.sin(2 * Math.PI * 55 * t));
}
// sinos: resultado "42", veredito e chamada final
for (const [at, m] of [[9.6, 81], [9.72, 88], [18.1, 81], [18.22, 85], [18.34, 88], [22.1, 93], [43.6, 81], [43.75, 84], [43.9, 88]]) {
  add(at, 1.4, (t) => .09 * Math.exp(-t * 3.5) * (Math.sin(2 * Math.PI * hz(m) * t) + .3 * Math.sin(2 * Math.PI * hz(m) * 2.76 * t)), .2);
}
[45, 57, 60, 64, 69].forEach((m) => add(45.5, 2.5, (t) => .07 * env(t, 2.5, .01, 1.8) * Math.sin(2 * Math.PI * hz(m) * t)));
let peak = 0;
for (let i = 0; i < N; i++) peak = Math.max(peak, Math.abs(L[i]), Math.abs(R[i]));
const wav = Buffer.alloc(44 + N * 4);
wav.write('RIFF', 0); wav.writeUInt32LE(36 + N * 4, 4); wav.write('WAVEfmt ', 8); wav.writeUInt32LE(16, 16);
wav.writeUInt16LE(1, 20); wav.writeUInt16LE(2, 22); wav.writeUInt32LE(SR, 24); wav.writeUInt32LE(SR * 4, 28);
wav.writeUInt16LE(4, 32); wav.writeUInt16LE(16, 34); wav.write('data', 36); wav.writeUInt32LE(N * 4, 40);
for (let i = 0; i < N; i++) {
  const fade = Math.min(1, i / SR, (N - i) / (SR * .8));
  wav.writeInt16LE(Math.round(L[i] / peak * .9 * fade * 32767), 44 + i * 4);
  wav.writeInt16LE(Math.round(R[i] / peak * .9 * fade * 32767), 46 + i * 4);
}
writeFileSync(join(scratch, 'soundtrack.wav'), wav);
console.log('ok', (html.length / 1e6).toFixed(2) + ' MB', 'pico', peak.toFixed(2), 'quadrado', mySide.toFixed(2));
