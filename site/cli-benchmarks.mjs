import {readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

const esc = value => String(value ?? '').replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;');
const labelsPt = {'json-project':'Projeção JSON','json-select':'Filtro JSON','literal-search':'Busca literal','awk-fields':'Projeção de campos'};
const fmt = (n,pt) => Number(n).toLocaleString(pt?'pt-BR':'en-US',{minimumFractionDigits:2,maximumFractionDigits:2});
const hash = /^[a-f0-9]{64}$/;
export function validateReceipt(data) {
 if(data?.schema_version!==1 || !Array.isArray(data.workloads) || !data.environment || !data.methodology) throw Error('Invalid native CLI benchmark receipt');
 for(const w of data.workloads){
  if(!w.id || !w.name || !hash.test(w.expected_output_sha256) || !hash.test(w.input_sha256) || !Number.isSafeInteger(w.input_bytes)|| w.input_bytes<=0 || !Array.isArray(w.results)) throw Error('Invalid workload '+w.id);
  const tools=new Set();
  for(const r of w.results){
   if(!r.tool || !r.label || tools.has(r.tool) || !['ok','skipped','error'].includes(r.status))throw Error('Invalid tool result '+w.id);
   tools.add(r.tool);
   if(r.status==='ok' && (!Number.isFinite(r.median_ms) || r.median_ms<=0 || !Number.isFinite(r.p95_ms) || r.p95_ms<r.median_ms || r.output_sha256!==w.expected_output_sha256 || !Array.isArray(r.samples_ms) || r.samples_ms.length!==data.methodology.samples || r.samples_ms.some(t=>!Number.isFinite(t)||t<=0))) throw Error('Unverified benchmark result '+w.id+' / '+r.tool);
  }
 }
 return data;
}
export function renderCliBenchmarks(data,{pt=false,home=false,baseline=null}={}) {
 validateReceipt(data);
 if(baseline) validateReceipt(baseline);
 const title=pt?'Ferramentas de terminal':'Native CLI benchmarks';
 const intro=pt?'Tempo real do processo completo, incluindo inicialização e E/S. Menor é melhor. Saída verificada byte a byte.':'Whole-process runtime, including startup and I/O. Lower is better. Byte-identical output verified.';
 const detail=pt?'Metodologia e resultados completos':'Methodology and full results';
 let rows='';
 for(const w of data.workloads){
  const measured=w.results.filter(r=>r.status==='ok');
  const scale=Math.max(...measured.map(r=>r.median_ms),1);
  let series='';
  const winner=measured.reduce((best,r)=>!best||r.median_ms<best.median_ms?r:best,null);
  for(const r of w.results){
   const version=r.version?.split('\n')[0]??'';
   const name=esc(version.toLowerCase().startsWith(r.label.toLowerCase()+' ')?version:r.label+' '+version);
   if(r.status==='ok'){
    series+='<li class="cli-bench-row'+(r.tool==='mikasa'?' is-mikasa':'')+'"><span class="cli-bench-label">'+name+(r===winner?' <small class="cli-bench-winner">'+(pt?'Menor mediana':'Lowest median')+'</small>':'')+'</span><strong>'+fmt(r.median_ms,pt)+' ms</strong><span class="cli-bench-track" aria-hidden="true"><i style="width:'+(100*r.median_ms/scale).toFixed(3)+'%"></i></span>'+(!home?'<span class="cli-bench-tail">p95 '+fmt(r.p95_ms,pt)+' ms</span>':'')+'</li>';
   } else {
    series+='<li class="cli-bench-row is-missing"><span>'+name+'</span><small>'+(pt?'Sem medição':'Not measured')+'</small>'+(!home?'<span class="cli-bench-tail">'+esc(r.reason??r.status)+'</span>':'')+'</li>';
   }
  }
  const prior=baseline?.workloads.find(b=>b.id===w.id&&b.input_sha256===w.input_sha256&&b.expected_output_sha256===w.expected_output_sha256)?.results.find(r=>r.tool==='mikasa'&&r.status==='ok');
  const before=prior&&baseline.mikasa_revision!==data.mikasa_revision?'<p class="cli-bench-note">'+(pt?'Mikasa anterior: ':'Previous Mikasa: ')+fmt(prior.median_ms,pt)+' ms</p>':'';
  rows+='<figure class="cli-bench-card"><figcaption>'+esc(pt?(labelsPt[w.id]??w.name):w.name)+'</figcaption><p>'+fmt(w.input_bytes/1048576,pt)+' MiB · '+(pt?'mediana':'median')+'</p><ul>'+series+'</ul>'+before+'</figure>';
 }
 const platform=esc(data.environment.platform);
 const cpu=esc(data.environment.cpu);
 const footer='<p class="cli-bench-note">'+cpu+' · '+platform+' · '+esc(data.environment.filesystem??'')+' · '+esc(data.mikasa_revision?.slice(0,10)??'')+' · '+data.methodology.samples+' '+(pt?'amostras após':'samples after')+' '+data.methodology.warmup+' '+(pt?'aquecimentos. Os resultados valem para estes filtros e entradas, não para todos os recursos de cada ferramenta.':'warm-ups. These results apply to these filters and inputs, not every feature of each tool.')+'</p>';
 const workers=data.methodology.mikasa_jq_parallelism;
 const workerText=workers?'<p class="cli-bench-note">'+(pt?'JSON: paralelismo padrão adaptativo, até ':'JSON: default adaptive parallel projection, up to ')+esc(workers.max_workers_per_full_batch)+(pt?' workers por lote. Ferramentas rivais usam os próprios padrões.':' workers per batch. Rival tools use their own defaults.')+'</p>':'';
 const link=home?'<a class="text-link" href="./docs/benchmarks/#cli-tools">'+detail+' →</a>':'';
 const commands=home?'': '<details class="cli-bench-method"><summary>'+(pt?'Comandos e hashes de validação':'Commands and validation hashes')+'</summary>'+data.workloads.map(w=>'<h3>'+esc(pt?(labelsPt[w.id]??w.name):w.name)+'</h3><p><code>SHA-256: '+esc(w.expected_output_sha256)+'</code></p><ul>'+w.results.map(r=>'<li><strong>'+esc(r.label)+'</strong>: <code>'+esc((r.argv??[]).map(a=>JSON.stringify(a)).join(' '))+'</code></li>').join('')+'</ul>').join('')+'</details><p><a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/cli-tools.json">'+(pt?'Dados brutos (JSON)':'Raw JSON receipt')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/cli-tools-initial.json">'+(pt?'Medição anterior':'Previous receipt')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/scripts/bench_native_cli.py">'+(pt?'Script reproduzível':'Reproduction harness')+'</a></p>';
 return '<div class="cli-bench-content"><h2 id="cli-tools">'+title+'</h2><p>'+intro+'</p><div class="cli-bench-grid">'+rows+'</div>'+footer+workerText+link+commands+'</div>';
}

export function renderBufferBenchmark(data,pt=false){
 if(!data || !data.workloads || !Number.isInteger(data.samples))throw Error('Invalid Buffer receipt');
 let cards='';
 for(const [key,value] of Object.entries(data.workloads)){
  const before=value.baseline.median_ms,after=value.optimized.median_ms;
  if(!Number.isFinite(before)||!Number.isFinite(after)||before<=0||after<=0||!Number.isFinite(value.checksum))throw Error('Invalid Buffer workload');
  const label=key==='dense'?(pt?'Alocação densa':'Dense allocation'):(pt?'Pool fragmentado':'Fragmented pool');
  const scale=Math.max(before,after);
  cards+='<figure class="cli-bench-card"><figcaption>'+label+' · '+fmt(before/after,pt)+'×</figcaption><ul>'+[[pt?'Anterior':'Before',before,false],[pt?'Otimizado':'Optimized',after,true]].map(([n,v,m])=>'<li class="cli-bench-row'+(m?' is-mikasa':'')+'"><span>'+n+'</span><strong>'+fmt(v,pt)+' ms</strong><span class="cli-bench-track" aria-hidden="true"><i style="width:'+(100*v/scale).toFixed(3)+'%"></i></span></li>').join('')+'</ul></figure>';
 }
 return '<div class="cli-bench-content"><h2 id="buffer-kernel">'+(pt?'Alocador nativo de Buffer':'Native Buffer allocator')+'</h2><p>'+(pt?'Microbenchmark do alocador interno: versões anterior e otimizada do Mikasa, não uma comparação com Rust ou o tempo total de um programa.':'Internal allocator microbenchmark: before vs. after Mikasa, not Rust or whole-program execution.')+'</p><div class="cli-bench-grid">'+cards+'</div><p class="cli-bench-note">'+esc(data.cpu)+' · '+esc(data.platform)+' · '+data.samples+' '+(pt?'amostras alternadas, checksums idênticos.':'alternating samples, identical checksums.')+' <a href="https://github.com/liy77/mikasa/blob/main/docs/native-buffer-allocator-performance.md">'+(pt?'Reprodução e metodologia':'Reproduction and methodology')+'</a>.</p></div>';
}

export async function renderCliBenchmarkPages(source,stage){
 let data;
 try{data=JSON.parse(await readFile(join(source,'..','docs','benchmarks','cli-tools.json'),'utf8'));}
 catch(e){if(e.code==='ENOENT')return;throw e;}
 let baseline;
 try{baseline=JSON.parse(await readFile(join(source,'..','docs','benchmarks','cli-tools-initial.json'),'utf8'));}catch(e){if(e.code!=='ENOENT')throw e;}
 let buffer;
 try{buffer=JSON.parse(await readFile(join(source,'..','docs','benchmarks','native-buffer-allocator.json'),'utf8'));}catch(e){if(e.code!=='ENOENT')throw e;}
 const pages=[['index.html',false,true],['docs/benchmarks/index.html',false,false],['docs/pt-br/benchmarks/index.html',true,false]];
 for(const [name,pt,home] of pages){
  const p=join(stage,name);let html=await readFile(p,'utf8');
  const marker=home?/<div\b[^>]*id="cli-bench-mount"[^>]*>\s*<\/div>/:/<div id="cli-tools"><!-- Native CLI benchmark receipt --><\/div>/;
  if(!marker.test(html))throw Error('Missing benchmark mount '+name);
  html=html.replace(marker,renderCliBenchmarks(data,{pt,home,baseline})+(buffer?renderBufferBenchmark(buffer,pt):''));
  // The article outline/navigation must link to the actual results.
  if(!home)html=html.replace(/(<nav class="docs-toc"[^>]*>)/,'$1<a href="#cli-tools">'+(pt?'Ferramentas CLI':'CLI tools')+'</a> ');
  await writeFile(p,html);
 }
}
