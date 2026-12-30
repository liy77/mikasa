import {readFile, writeFile, readdir} from 'node:fs/promises';
import {join} from 'node:path';
import {createHash} from 'node:crypto';
import {allLibraries} from './library-guides.mjs';

const esc = value => String(value ?? '').replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;');
const labelsPt = {'json-project':'Projeção JSON','json-select':'Filtro JSON','literal-search':'Busca literal','awk-fields':'Projeção de campos'};
const fmt = (n,pt) => Number(n).toLocaleString(pt?'pt-BR':'en-US',{minimumFractionDigits:2,maximumFractionDigits:2});
const hash = /^[a-f0-9]{64}$/;
export function formatBytes(n,pt=false){
 const units=['bytes','KiB','MiB','GiB','TiB','PiB'];
 let value=n,index=0;
 while(value>=1024&&index<units.length-1){value/=1024;index++;}
 // Avoid displaying 1024.00 KiB when rounding would cross a unit boundary.
 if(index>0&&Math.round(value*100)/100>=1024&&index<units.length-1){value/=1024;index++;}
 return value.toLocaleString(pt?'pt-BR':'en-US',{minimumFractionDigits:index?2:0,maximumFractionDigits:index?2:0})+' '+units[index];
}
const validSize=n=>Number.isSafeInteger(n)&&n>0;
const binarySize=(n,pt)=>(pt?'Binário: ':'Binary: ')+(validSize(n)?formatBytes(n,pt):(pt?'não registrado':'not recorded'));
const reproductionLink=pt=>'<section class="cli-bench-content" data-benchmark-reproduce><h2>'+ (pt?'Não confia? Teste você mesmo':'Don’t trust? Test yourself')+'</h2><p>'+(pt?'Rode os mesmos testes, examine os resultados brutos e confira os tamanhos dos executáveis na sua máquina.':'Run the same tests, inspect the raw results and check executable sizes on your own machine.')+'</p><a class="text-link" href="https://github.com/liy77/mikasa/tree/main/scripts/benchmarks">'+(pt?'Todos os scripts e instruções de benchmark':'All benchmark scripts and instructions')+' →</a></section>';
const compilerSize=(c,tool,pt)=>{
 const samples=c.executable_size_bytes?.[tool]?.samples;
 if(!Array.isArray(samples)||!samples.length||!samples.every(validSize))return binarySize(null,pt);
 const min=Math.min(...samples),max=Math.max(...samples);
 return (pt?'Binário: ':'Binary: ')+formatBytes(min,pt)+(min!==max?' – '+formatBytes(max,pt):'');
};

// Always show the unit next to the value. Durations at >= 1,000 ms are displayed in seconds.
const duration=(ms,pt)=>ms>=1000?fmt(ms/1000,pt)+' s':fmt(ms,pt)+' ms';
// Use actual silhouette artwork where a project supplies it; the remaining
// utilities use clearly identifiable monochrome lettermarks, not invented logos.
export function benchmarkMark(tool) {
 const mark=({mikasa:'mikasa',bjq:'blood',bgrep:'blood',bawk:'blood',blood:'blood',jq:'jq',ripgrep:'rg',gawk:'gnu',gnu:'gnu',rust:'rust',c:'c'})[tool];
 if(!mark)return '';
 const text=mark==='rg'?'rg':'';
 return '<span class="benchmark-mark mark-'+mark+'" aria-hidden="true"'+(mark==='rg'?' title="ripgrep command name; no dedicated upstream logo"':'')+'>'+text+'</span>';
}
function benchmarkName(r) {
 const version=r.version?.match(/\bv?\d+\.\d+(?:\.\d+)?(?:[-+][\w.-]+)?/)?.[0];
 return benchmarkMark(r.tool)+'<span class="bench-tool-name">'+esc(r.label)+(version?'<small class="bench-tool-version">'+esc(version)+'</small>':'')+'</span>';
}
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
export function renderCliBenchmarks(data,{pt=false,home=false,baseline=null,workloadIds=null,library=null}={}) {
 validateReceipt(data);
 if(baseline) validateReceipt(baseline);
 const workloads=workloadIds?data.workloads.filter(w=>workloadIds.includes(w.id)):data.workloads;
 const title=library?(pt?'Desempenho de '+library:library+' benchmarks'):(pt?'Ferramentas de terminal':'Native CLI benchmarks');
 const intro=pt?'Tempo real do processo completo, incluindo inicialização e E/S. Menor é melhor. Saída verificada byte a byte.':'Whole-process runtime, including startup and I/O. Lower is better. Byte-identical output verified.';
 const detail=pt?'Metodologia e resultados completos':'Methodology and full results';
 let rows='';
 for(const w of workloads){
  const measured=w.results.filter(r=>r.status==='ok');
  const scale=Math.max(...measured.map(r=>r.median_ms),1);
  let series='';
  const best=Math.min(...measured.map(r=>r.median_ms));
  for(const r of w.results){
   const name=benchmarkName(r);
   if(r.status==='ok'){
    series+='<li class="cli-bench-row'+(r.tool==='mikasa'?' is-mikasa':'')+(r.median_ms===best?' is-winner':'')+'"><span class="cli-bench-label">'+name+(r.median_ms===best?' <small class="cli-bench-winner">'+(pt?'Menor mediana':'Lowest median')+'</small>':'')+'</span><strong>'+fmt(r.median_ms,pt)+' ms</strong><span class="cli-bench-track" aria-hidden="true"><i style="width:'+(100*r.median_ms/scale).toFixed(3)+'%"></i></span>'+'<span class="cli-bench-tail">'+(!home?'p95 '+fmt(r.p95_ms,pt)+' ms · ':'')+binarySize(r.binary_size_bytes,pt)+'</span>'+'</li>';
   } else {
    series+='<li class="cli-bench-row is-missing"><span>'+name+'</span><small>'+(pt?'Sem medição':'Not measured')+'</small>'+(!home?'<span class="cli-bench-tail">'+esc(r.reason??r.status)+'</span>':'')+'</li>';
   }
  }
  rows+='<figure class="cli-bench-card" data-benchmark-workload="'+esc(w.id)+'" data-benchmark-motion><figcaption>'+esc(pt?(labelsPt[w.id]??w.name):w.name)+'</figcaption><p>'+formatBytes(w.input_bytes,pt)+' · '+(pt?'mediana':'median')+'</p><ul>'+series+'</ul></figure>';
 }
 const platform=esc(data.environment.platform);
 const cpu=esc(data.environment.cpu);
 const footer='<p class="cli-bench-note">'+cpu+' · '+platform+' · '+esc(data.environment.filesystem??'')+' · '+esc(data.mikasa_revision?.slice(0,10)??'')+' · '+data.methodology.samples+' '+(pt?'amostras após':'samples after')+' '+data.methodology.warmup+' '+(pt?'aquecimentos. Os resultados valem para estes filtros e entradas, não para todos os recursos de cada ferramenta.':'warm-ups. These results apply to these filters and inputs, not every feature of each tool.')+'</p>';
 const workers=(!workloadIds||workloadIds.some(id=>id.startsWith('json-')))&&data.methodology.mikasa_jq_parallelism;
 const grepWorkers=(!workloadIds||workloadIds.includes('literal-search'))&&data.methodology.mikasa_grep_parallelism;
 const adaptiveGrep=grepWorkers&&Number.isFinite(grepWorkers.adaptive_min_file_bytes)&&Number.isFinite(grepWorkers.adaptive_initial_workers)&&Number.isFinite(grepWorkers.adaptive_widen_output_fraction);
 const hybridGrep=adaptiveGrep&&Number.isFinite(grepWorkers.sequential_block_bytes)&&Number.isFinite(grepWorkers.parallel_entry_output_fraction)&&Number.isFinite(grepWorkers.parallel_leave_output_fraction);
 const grepText=grepWorkers?'<p class="cli-bench-note">'+(hybridGrep?(pt?'Grep: blocos sequenciais de ':'Grep: sequential blocks of ')+fmt(grepWorkers.sequential_block_bytes/1024,pt)+' KiB; '+(pt?'pipeline ordenado para saída densa, ativa a ':'ordered pipeline for dense output, enters at ')+fmt(grepWorkers.parallel_entry_output_fraction*100,pt)+'% '+(pt?'e retorna ao modo sequencial abaixo de ':'and returns to sequential below ')+fmt(grepWorkers.parallel_leave_output_fraction*100,pt)+'% '+(pt?'por ':'for ')+esc(grepWorkers.parallel_leave_streak)+(pt?' blocos consecutivos.':' consecutive blocks.'):adaptiveGrep?(pt?'Grep: pipeline adaptativo ordenado. Em arquivos a partir de ':'Grep: ordered adaptive pipeline. On files of at least ')+fmt(grepWorkers.adaptive_min_file_bytes/1048576,pt)+' MiB, '+(pt?'começa com ':'starts with ')+esc(grepWorkers.adaptive_initial_workers)+(pt?' workers e amplia até ':' workers and widens to ')+esc(grepWorkers.max_workers)+(pt?' quando a saída atinge ':' when output reaches ')+fmt(grepWorkers.adaptive_widen_output_fraction*100,pt)+'%.':(pt?'Grep: pipeline ordenado de arquivos grandes, até ':'Grep: ordered large-file pipeline, up to ')+esc(grepWorkers.max_workers)+(pt?' workers.':' workers.'))+'</p>':'';
 const awkWorkers=(!workloadIds||workloadIds.includes('awk-fields'))&&data.methodology.mikasa_awk_parallelism;
 const awkText=awkWorkers?'<p class="cli-bench-note">'+(pt?'AWK: projeção paralela ordenada com validação UTF-8, até ':'AWK: ordered parallel projection with UTF-8 validation, up to ')+esc(awkWorkers.max_workers)+(pt?' workers.':' workers.')+'</p>':'';
 const workerText=workers?'<p class="cli-bench-note">'+(pt?'JSON: paralelismo padrão adaptativo, até ':'JSON: default adaptive parallel projection, up to ')+esc(workers.max_workers_per_full_batch)+(pt?' workers por lote. Ferramentas rivais usam os próprios padrões.':' workers per batch. Rival tools use their own defaults.')+'</p>':'';
 const link=library?'<a class="text-link" href="/mikasa/docs/'+(pt?'pt-br/':'')+'benchmarks/#cli-tools">'+detail+'</a>':home?'<a class="text-link" href="./docs/benchmarks/#cli-tools">'+detail+' →</a>':'';
 const commands=home?'': '<details class="cli-bench-method"><summary>'+(pt?'Comandos e hashes de validação':'Commands and validation hashes')+'</summary>'+workloads.map(w=>'<h3>'+esc(pt?(labelsPt[w.id]??w.name):w.name)+'</h3><p><code>SHA-256: '+esc(w.expected_output_sha256)+'</code></p><ul>'+w.results.map(r=>'<li><strong>'+esc(r.label)+'</strong>: <code>'+esc((r.argv??[]).map(a=>JSON.stringify(a)).join(' '))+'</code></li>').join('')+'</ul>').join('')+'</details><p><a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/cli-tools.json">'+(pt?'Dados brutos (JSON)':'Raw JSON receipt')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/cli-tools-initial.json">'+(pt?'Medição anterior':'Previous receipt')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/scripts/bench_native_cli.py">'+(pt?'Script reproduzível':'Reproduction harness')+'</a></p>';
 return '<div class="cli-bench-content"><h2 id="'+(library?'library-benchmark':'cli-tools')+'">'+title+'</h2><p>'+intro+'</p><div class="cli-bench-grid'+(workloads.length===1?' cli-bench-single':'')+'">'+rows+'</div>'+footer+workerText+grepText+awkText+link+commands+'</div>';
}

export function renderBufferBenchmark(data,pt=false){
 if(!data || !data.workloads || !Number.isInteger(data.samples))throw Error('Invalid Buffer receipt');
 let cards='';
 for(const [key,value] of Object.entries(data.workloads)){
  const before=value.baseline.median_ms,after=value.optimized.median_ms;
  if(!Number.isFinite(before)||!Number.isFinite(after)||before<=0||after<=0||!Number.isFinite(value.checksum))throw Error('Invalid Buffer workload');
  const label=key==='dense'?(pt?'Alocação densa':'Dense allocation'):(pt?'Pool fragmentado':'Fragmented pool');
  cards+='<figure class="cli-bench-card" data-benchmark-motion><figcaption>'+label+'</figcaption><ul><li class="cli-bench-row is-mikasa"><span class="cli-bench-label">'+benchmarkMark('mikasa')+'Mikasa</span><strong>'+fmt(after,pt)+' ms</strong></li></ul></figure>';
 }
 return '<div class="cli-bench-content"><h2 id="buffer-kernel">'+(pt?'Alocador nativo de Buffer':'Native Buffer allocator')+'</h2><p>'+(pt?'Microbenchmark do alocador interno do Mikasa, não uma comparação com Rust ou o tempo total de um programa.':'Mikasa internal allocator microbenchmark, not Rust or whole-program execution.')+'</p><div class="cli-bench-grid">'+cards+'</div><p class="cli-bench-note">'+esc(data.cpu)+' · '+esc(data.platform)+' · '+data.samples+' '+(pt?'amostras alternadas, checksums idênticos.':'alternating samples, identical checksums.')+' <a href="https://github.com/liy77/mikasa/blob/main/docs/native-buffer-allocator-performance.md">'+(pt?'Reprodução e metodologia':'Reproduction and methodology')+'</a>.</p></div>';
}

// Decorate only actual measured columns. Older three-way tables have no
// comparable Blood result; a blank extra column is misleading. In a real
// four-way table (including a size-only historical pilot), mark the existing
// Blood heading once, never append a duplicate.
export function decorateNativeBenchmarks(html,pt=false) {
 const heading=(name,tool)=>'<th scope="col"><span class="bench-heading">'+benchmarkMark(tool)+esc(name)+'</span></th>';
 html=html.replace(/<table class="results">[\s\S]*?<\/table>/g, table=>{
  if(!table.includes('<th scope="col">Mikasa</th>')||!table.includes('<th scope="col">C23</th>'))return table;
  return table.replace('<th scope="col">Mikasa</th>',heading('Mikasa','mikasa'))
   .replace('<th scope="col">Rust</th>',heading('Rust','rust'))
   .replace('<th scope="col">C23</th>',heading('C23','c'))
   .replace('<th scope="col">Blood</th>',heading('Blood','blood'));
 });
 return html.replace(/<table class="bar-table">[\s\S]*?<\/table>/g,table=>table
  .replace('<table class="bar-table">','<table class="bar-table" data-benchmark-motion>')
  .replace(/<th scope="col">(Mikasa AOT)<\/th>/g,(_,name)=>heading(name,'mikasa'))
  .replace(/<th scope="col">(C · GCC -O3)<\/th>/g,(_,name)=>heading(name,'c'))
  .replace(/<tr>[\s\S]*?<\/tr>/g,row=>{
   const cells=[...row.matchAll(/<td(?:\s[^>]*)?>([0-9]+(?:[.,][0-9]+)?)/g)];
   if(cells.length!==2)return row;
   const values=cells.map(m=>Number(m[1].replace(',','.'))),minimum=Math.min(...values);
   let at=0;return row.replace(/<td(?:\s[^>]*)?>/g,tag=>values[at++]===minimum?'<td class="bench-fastest">':tag);
  }));
}

const fourTools=['mikasa','rust','c','blood'];
const fourCases={
 recurrence:[1766709249,'Recurrence','Recorrência'],addsub:[6340620445103,'Add / subtract','Adição e subtração'],
 branch:[743708,'Branching','Desvios'],calls:[28712,'Function calls','Chamadas de função'],
 signed:[66813327,'Signed remainder','Resto com sinal'],links:[131068846558,'Vector traversal','Percurso de vetor'],
 scale:[130816,'512 functions','512 funções']
};
const fourLabels={mikasa:'Mikasa',rust:'Rust',c:'C23',blood:'Blood'};
// The four-compiler table is replaced only by a complete, internally
// consistent receipt. Never combine older three-way timings with new Blood.
export function validateCompilerReceipt(receipt,{requireExecutableSizes=false}={}) {
 if(!receipt || !Number.isSafeInteger(receipt.samples)||receipt.samples<1 || !Number.isSafeInteger(receipt.warmup)||receipt.warmup<1 || !receipt.cases||!receipt.versions||!receipt.probes)throw Error('Incomplete four-compiler receipt');
 for(const tool of fourTools){if(!hash.test(receipt.versions[tool]?.sha256)||!receipt.versions[tool]?.version)throw Error('Missing compiler provenance: '+tool);}
 for(const probe of ['add_max','sub_min','mul_max','rem_min','rem_zero']){
  for(const tool of fourTools){if(!receipt.probes[probe]?.[tool]?.returncode||!receipt.probes[probe]?.[tool]?.stderr)throw Error('Unchecked compiler failure probe: '+probe+'/'+tool);}
 }
 const sized=requireExecutableSizes||receipt.schema_version===2;
 if(sized&&(!hash.test(receipt.checked_header_sha256??'')||!receipt.filesystem||!receipt.recorded_at||!receipt.methodology?.artifact_sizes))throw Error('Missing compiler artifact provenance');
 for(const [name,[checksum]] of Object.entries(fourCases)){
  const result=receipt.cases[name];
  if(result?.checksum!==checksum)throw Error('Incorrect native checksum '+name);
  const expected=String(checksum)+'\n';
  if(sized&&(result.output_verification?.stdout_sha256!==createHash('sha256').update(expected).digest('hex')||result.output_verification?.stdout_bytes!==Buffer.byteLength(expected)||result.output_verification?.exit_status!==0||result.output_verification?.stderr_bytes!==0))throw Error('Missing exact compiler output verification '+name);
  for(const tool of fourTools){
   if(!hash.test(result.source_sha256?.[tool]))throw Error('Missing source hash '+name+'/'+tool);
   if(sized){
    const artifact=result.executable_size_bytes?.[tool];
    if(!Array.isArray(artifact?.samples)||artifact.samples.length!==receipt.samples||!artifact.samples.every(validSize)||!Array.isArray(artifact.sample_sha256)||artifact.sample_sha256.length!==receipt.samples||!artifact.sample_sha256.every(n=>hash.test(n))||!Array.isArray(artifact.sha256)||artifact.sha256.join(',')!==[...new Set(artifact.sample_sha256)].sort().join(',')||result.output_verification.verified_runs?.[tool]!==receipt.samples+receipt.warmup)throw Error('Missing measured executable size or hash '+name+'/'+tool);
   }
   for(const phase of name==='scale'?['compile']:['compile','run']){
    const sample=result.timings?.[phase]?.[tool];
    if(!sample||!Array.isArray(sample.raw_ns)||sample.raw_ns.length!==receipt.samples||sample.raw_ns.some(n=>!Number.isSafeInteger(n)||n<=0))throw Error('Unverified timing '+name+'/'+phase+'/'+tool);
    const sorted=[...sample.raw_ns].sort((a,b)=>a-b),middle=(sorted.length-1)/2;
    const median=(sorted[Math.floor(middle)]+sorted[Math.ceil(middle)])/2000;
    const p90=sorted[Math.ceil(sorted.length*.9)-1]/1000;
    if(!Number.isFinite(sample.median_us)||Math.abs(sample.median_us-median)>1e-6||!Number.isFinite(sample.p90_us)||Math.abs(sample.p90_us-p90)>1e-6)throw Error('Timing aggregate mismatch '+name+'/'+phase+'/'+tool);
   }
  }
 }
 return receipt;
}
const currentCompilerReceiptFile='native-four-sized-3681fc9-2026-12-25.json';
const historicalCompilerReceiptFile='native-four-2858a6b.json';
export function renderCompilerReceipt(receipt,pt=false,sourceFile=receipt?.schema_version===2?currentCompilerReceiptFile:historicalCompilerReceiptFile) {
 validateCompilerReceipt(receipt);
 if(!/^[a-z0-9_.-]+\.json$/.test(sourceFile))throw Error('Invalid compiler receipt filename');
 const headings='<th scope="col">'+(pt?'Carga':'Workload')+'</th>'+fourTools.map(tool=>'<th scope="col"><span class="bench-heading">'+benchmarkMark(tool)+fourLabels[tool]+'</span></th>').join('');
 const table=phase=>{
  const cap=phase==='compile'?(pt?'Compilação · mediana (p90), duração':'Compilation · median (p90), duration'):(pt?'Execução · mediana (p90), duração':'Execution · median (p90), duration');
  return '<div class="table-scroll" role="region" tabindex="0" aria-label="'+cap+'"><table class="results four-compiler-table"><caption>'+cap+'</caption><thead><tr>'+headings+'</tr></thead><tbody>'+Object.entries(fourCases).filter(([name])=>phase==='compile'||name!=='scale').map(([name,[,en,br]])=>{
   const sample=receipt.cases[name].timings[phase];
   const best=Math.min(...fourTools.map(tool=>sample[tool].median_us));
   return '<tr><th scope="row">'+(pt?br:en)+'</th>'+fourTools.map(tool=>{
    const elapsed=sample[tool].median_us;
    return '<td'+(elapsed===best?' class="bench-fastest"':'')+' title="'+fmt(elapsed/1000,pt)+' ms">'+duration(elapsed/1000,pt)+' <small>('+duration(sample[tool].p90_us/1000,pt)+')</small>'+'<small>'+compilerSize(receipt.cases[name],tool,pt)+'</small>'+(elapsed===best?'<span class="bench-delta">'+(pt?'Menor mediana':'Lowest median')+'</span>':'')+'</td>';
   }).join('')+'</tr>';
  }).join('')+'</tbody></table></div>';
 };
 const intro=pt?'Quatro compiladores na mesma execução, com aritmética i64 verificada, checksums idênticos e cinco testes de falha por compilador. O cache de objetos do Blood foi desabilitado. A carga de 512 funções mede apenas compilação.':'Four compilers in the same run, with checked i64 arithmetic, identical checksums and five failure probes per compiler. Blood object caching was disabled. The 512-function workload measures compilation only.';
 const metadata=esc(receipt.cpu)+' · '+esc(receipt.platform)+(receipt.filesystem?' · '+esc(receipt.filesystem):'')+' · CPU '+esc(receipt.affinity?.join(',')??'')+' · '+receipt.samples+(pt?' amostras após ':' samples after ')+receipt.warmup+(pt?' aquecimentos.':' warm-ups.');
 const sizes=receipt.schema_version===2?(pt?'Os tamanhos são dos executáveis reais desta mesma rodada, sem etapa extra de strip ou compressão, e não incluem bibliotecas externas. Cada amostra tem SHA-256 e saída verificada.':'Sizes are the actual executable files from this same run, without separate stripping or compression, excluding external libraries. Every sample has a SHA-256 and verified output.'):'';
 const results=Object.values(receipt.cases);
 const wins=phase=>results.filter(c=>c.timings[phase]&&fourTools.slice(1).every(t=>c.timings[phase].mikasa.median_us<c.timings[phase][t].median_us)).length;
 const smaller=(c,t)=>Math.max(...c.executable_size_bytes.mikasa.samples)<Math.min(...c.executable_size_bytes[t].samples);
 const summary=receipt.schema_version===2?(pt?'Nesta suíte medida, Mikasa teve a menor mediana em '+wins('compile')+'/7 compilações e '+wins('run')+'/6 execuções. Gerou os menores arquivos entre os quatro em '+results.filter(c=>fourTools.slice(1).every(t=>smaller(c,t))).length+'/7 cargas, e arquivos menores que Blood em '+results.filter(c=>smaller(c,'blood')).length+'/7. Isso não garante liderança em todos os programas ou em p90.':'In this measured suite, Mikasa had the lowest median in '+wins('compile')+'/7 compilations and '+wins('run')+'/6 executions. It produced the smallest files among all four in '+results.filter(c=>fourTools.slice(1).every(t=>smaller(c,t))).length+'/7 workloads, and smaller files than Blood in '+results.filter(c=>smaller(c,'blood')).length+'/7. This does not guarantee leadership for every program or p90.'):'';

 return '<h2 id="checked">'+(pt?'Compilação e execução com verificações':'Building and running with checks')+'</h2><p>'+intro+'</p><p class="bench-note">'+metadata+' '+(pt?'1 s = 1.000 ms. Menor duração é melhor.':'1 s = 1,000 ms. Shorter duration is better.')+'</p>'+(sizes?'<p class="bench-note">'+esc(sizes)+'</p>':'')+(summary?'<p class="bench-note">'+esc(summary)+'</p>':'')+table('compile')+table('run')+'<p><a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/'+esc(sourceFile)+'">'+(pt?'Dados brutos e comandos':'Raw receipt and commands')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/scripts/benchmarks/native/README-four.md">'+(pt?'Reprodução':'Reproduction')+'</a>.</p>';
}
export function renderCompilerSizePilot(receipt,pt=false){
 if(!receipt)return '';
 const rows=Object.entries(receipt.cases??{}).filter(([name,c])=>fourCases[name]&&fourTools.every(tool=>c.executable_size_bytes?.[tool]?.samples?.length&&c.executable_size_bytes[tool].samples.every(validSize)));
 if(!rows.length)return '';
 const label=pt?'Tamanho dos executáveis · medição separada':'Executable sizes · separate measurement';
 return '<section class="cli-bench-content" data-compiler-size-pilot><h3>'+label+'</h3><p>'+(pt?'Piloto de 25/12/2026, binários gerados pelos mesmos tipos de teste; não são os arquivos da rodada de tempos acima. Tamanho do arquivo, sem contar bibliotecas externas.':'December 25, 2026 pilot, executables generated for the same kinds of workloads; not the binaries from the timing round above. File size, excluding external libraries.')+'</p><div class="table-scroll"><table class="results"><caption>'+label+'</caption><thead><tr><th scope="col">'+(pt?'Carga':'Workload')+'</th>'+fourTools.map(tool=>'<th scope="col">'+fourLabels[tool]+'</th>').join('')+'</tr></thead><tbody>'+rows.map(([name,c])=>'<tr><th scope="row">'+fourCases[name][pt?2:1]+'</th>'+fourTools.map(tool=>'<td>'+compilerSize(c,tool,pt)+'</td>').join('')+'</tr>').join('')+'</tbody></table></div><p><a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/native-size-pilot-2026-12-25.json">'+(pt?'Dados e hashes do piloto':'Pilot data and hashes')+'</a></p></section>';
}
export function renderCompilerHome(receipt) {
 validateCompilerReceipt(receipt);
 const values=receipt.cases.scale.timings.compile;
 const best=Math.min(...fourTools.map(tool=>values[tool].median_us));
 const max=Math.max(...fourTools.map(tool=>values[tool].median_us))/1000;
 const scale=Math.ceil(max/Math.pow(10,Math.floor(Math.log10(max))))*Math.pow(10,Math.floor(Math.log10(max)));
 return '<figure class="benchmark-figure" data-benchmark-motion><figcaption>Median, lower is better <span>0–'+duration(scale,false)+'</span></figcaption><ul class="benchmark-rows" role="list">'+fourTools.map(tool=>{
  const value=values[tool].median_us/1000;
  return '<li class="benchmark-'+(tool==='mikasa'?'astra':tool)+(values[tool].median_us===best?' is-winner':'')+'" style="--bench-width: '+(100*value/scale).toFixed(4)+'%"><span class="bench-heading">'+benchmarkMark(tool)+fourLabels[tool]+'</span><strong>'+duration(value,false)+'<small class="cli-bench-tail">'+compilerSize(receipt.cases.scale,tool,false)+'</small></strong><span aria-hidden="true" class="benchmark-track"></span></li>';
 }).join('')+'</ul><div aria-hidden="true" class="benchmark-scale"><span>0 ms</span><span>'+duration(scale/2,false)+'</span><span>'+duration(scale,false)+'</span></div></figure>';
}


const recordedLabel=(value,pt)=>typeof value==='string'?value:(pt?value?.pt:value?.en);
const recordedValue=(value,unit,pt)=>Number(value).toLocaleString(pt?'pt-BR':'en-US',{minimumFractionDigits:unit==='bytes'?0:unit==='ms'&&value<1?3:2,maximumFractionDigits:unit==='bytes'?0:unit==='ms'&&value<1?3:2});
export function renderRecordedLibraryBenchmark(data,key,pt=false,{heading=null,anchor='library-benchmark',sourceFile='library-recorded.json',guideLink=null}={}){
 if(data?.schema_version!==1||!data.libraries||!data.libraries[key])throw Error('Missing documented library measurement '+key);
 const lib=data.libraries[key];
 if(!/^docs\/en\/[a-z0-9_-]+\.md$/i.test(lib.source)||!Array.isArray(lib.cards)||!lib.cards.length)throw Error('Invalid documented source '+key);
 const cards=lib.cards.map(card=>{
  if(!card.id||!['ms','ns','µs','MiB/s','bytes'].includes(card.unit)||!['lower','higher','none'].includes(card.better)||!Array.isArray(card.results)||!card.results.length||card.results.some(r=>!r.label||!Number.isFinite(r.value)||r.value<=0))throw Error('Invalid library benchmark card '+key);
  const displayed=card.results.filter(r=>!r.reference_only);
  if(!displayed.length)throw Error('No displayed library result '+card.id);
  const values=displayed.map(r=>r.value),scale=Math.max(...values),compare=card.better!=='none'&&values.length>1;
  const best=compare?(card.better==='higher'?Math.max(...values):Math.min(...values)):null;
  const outputs=displayed.map(r=>r.output_bytes),sizeBest=outputs.every(v=>Number.isSafeInteger(v)&&v>0)?Math.min(...outputs):null;
  const reason=card.better==='higher'?(pt?'Maior vazão':'Higher throughput'):card.unit==='bytes'?(pt?'Menor saída':'Smaller output'):(pt?'Menor mediana':'Lowest median');
  const rows=displayed.map(r=>{
   const won=best!==null&&r.value===best;const outputWon=sizeBest!==null&&r.output_bytes===sizeBest;
   let tail=r.range?(pt?'Intervalo ':'Range ')+recordedValue(r.range[0],card.unit,pt)+'-'+recordedValue(r.range[1],card.unit,pt)+' '+card.unit:r.p95?(pt?'p95 ':'p95 ')+recordedValue(r.p95,card.unit,pt)+' '+card.unit:r.samples?(pt?'Amostras: ':'Samples: ')+r.samples:'';
   if(card.unit!=='bytes')tail=(tail?tail+' · ':'')+binarySize(r.binary_size_bytes,pt);
   if(sizeBest!==null)tail=(tail?tail+' · ':'')+(pt?'Saída: ':'Output: ')+formatBytes(r.output_bytes,pt)+(outputWon?' · '+(pt?'menor saída':'smallest output'):'');
   return '<li class="cli-bench-row'+(won?' is-winner':'')+'"><span class="cli-bench-label">'+benchmarkMark(r.tool)+'<span class="bench-tool-name">'+esc(recordedLabel(r.label,pt))+'</span>'+(won?'<small class="cli-bench-winner">'+reason+'</small>':'')+'</span><strong>'+(card.unit==='bytes'?formatBytes(r.value,pt):recordedValue(r.value,card.unit,pt)+' '+esc(card.unit))+'</strong>'+(compare?'<span class="cli-bench-track" aria-hidden="true"><i style="width:'+(100*r.value/scale).toFixed(3)+'%"></i></span>':'')+(tail?'<span class="cli-bench-tail'+(outputWon?' is-output-winner':'')+'">'+esc(tail)+'</span>':'')+'</li>';
  }).join('');
  return '<figure class="cli-bench-card" data-benchmark-motion data-benchmark-workload="'+esc(card.id)+'"><figcaption>'+esc(recordedLabel(card.title,pt))+'</figcaption><p>'+(!compare?(pt?'Mediana observada; sem rival medido.':'Observed median; no measured rival.'):card.better==='higher'?(pt?'Maior é melhor':'Higher is better'):(pt?'Menor é melhor':'Lower is better'))+'</p><ul>'+rows+'</ul></figure>';
 });
 const currentCards=cards.filter((_,index)=>!lib.cards[index].historical);
 const historicalCards=cards.filter((_,index)=>lib.cards[index].historical);
 const history=historicalCards.length?'<details class="cli-bench-method" data-benchmark-history><summary>'+(pt?'Histórico de versões anteriores (não são os resultados atuais)':'Previous-version history (not current results)')+'</summary><div class="cli-bench-grid">'+historicalCards.join('')+'</div></details>':'';
 return '<div class="cli-bench-content" data-recorded-benchmark="'+esc(key)+'"><h2 id="'+esc(anchor)+'">'+esc(heading??(pt?'Benchmark da biblioteca':'Library benchmark'))+'</h2><p>'+esc(recordedLabel(lib.note,pt))+'</p><div class="cli-bench-grid'+(currentCards.length===1?' cli-bench-single':'')+'">'+currentCards.join('')+'</div>'+history+'<p class="cli-bench-note">'+(pt?'Resumo de medições documentadas anteriormente; não é uma nova execução.':'Summary of previously documented measurements; not a new run.')+' <a href="https://github.com/liy77/mikasa/blob/main/'+esc(lib.source)+'">'+(pt?'Fonte e metodologia':'Source and methodology')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/'+esc(sourceFile)+'">'+(pt?'Dados estruturados':'Structured data')+'</a>'+(key==='lib-native-base64'?' · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/base64-pairs-2026-12-25.json">'+(pt?'Dados Base64':'Base64 receipt')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/base64-pairs-confirmation-2026-12-25.json">'+(pt?'Repetição':'Repeat')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/base64-pairs-small-2026-12-25.json">'+(pt?'Arquivos pequenos':'Small files')+'</a>':'')+(key==='lib-native-base64'?' · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/base64-gnu-inline-2026-12-25.json">'+(pt?'Reteste GNU anterior':'Previous GNU recheck')+'</a>':'')+(key==='lib-native-base64'?' · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/base64-blood-first-2026-12-25.json">'+(pt?'Comparação Blood':'Blood comparison')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/base64-blood-repeat-2026-12-25.json">'+(pt?'Repetição Blood':'Blood repeat')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/scripts/benchmarks/base64_blood.py">'+(pt?'Reprodução Blood':'Blood reproduction')+'</a>':'')+(key==='lib-fs'?' · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/fs-read-blocking-first-2026-12-25.json">'+(pt?'Leitura atual':'Current read')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/fs-read-blocking-repeat-2026-12-25.json">'+(pt?'Confirmação atual':'Current repeat')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/fs-read-polling-controls-2026-12-25.json">'+(pt?'Controles com espera antiga':'Old wait controls')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/fs-read-native-2026-12-25.json">'+(pt?'Medição FS completa':'Full FS receipt')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/fs-read-confirmation-2026-12-25.json">'+(pt?'Repetição FS':'FS repeat')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/fs-write-osync-first-2026-12-25.json">'+(pt?'Escrita atual':'Current write')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/fs-write-osync-repeat-2026-12-25.json">'+(pt?'Confirmação da escrita atual':'Current write repeat')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/fs-write-synced-2026-12-25.json">'+(pt?'Escrita sincronizada':'Synced write receipt')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/docs/benchmarks/fs-write-synced-repeat-2026-12-25.json">'+(pt?'Repetição da escrita':'Write repeat')+'</a> · <a href="https://github.com/liy77/mikasa/blob/main/scripts/benchmarks/fs/README.md">'+(pt?'Reprodução':'Reproduction')+'</a>':'')+(guideLink?' · <a href="'+esc(guideLink)+'">'+(pt?'Guia da biblioteca':'Library guide')+'</a>':'')+'.</p></div>';
}

const near=(a,b)=>Number.isFinite(a)&&Math.abs(a-b)<=0.000001;
function checkedTiming(r,samples){
 if(!r||!Array.isArray(r.samples_ms)||r.samples_ms.length!==samples||r.samples_ms.some(v=>!Number.isFinite(v)||v<=0))throw Error('Invalid grep timing samples');
 const sorted=[...r.samples_ms].sort((a,b)=>a-b),middle=(sorted.length-1)/2;
 if(!near(r.median_ms,(sorted[Math.floor(middle)]+sorted[Math.ceil(middle)])/2)||!near(r.p95_ms,sorted[Math.ceil(samples*.95)-1]))throw Error('Grep timing aggregates do not match samples');
 return r;
}
const grepTools=['mikasa','bgrep','ripgrep','baseline_mikasa'];
function grepStandardRow(receipt){
 validateReceipt(receipt);const w=receipt.workloads.find(w=>w.id==='literal-search');if(!w||!w.baseline_mikasa||w.baseline_mikasa.status!=='ok'||w.baseline_mikasa.output_sha256!==w.expected_output_sha256)throw Error('Missing verified grep baseline');
 const results=Object.fromEntries([...w.results,w.baseline_mikasa].map(r=>[r.tool,r]));
 for(const tool of grepTools){const r=results[tool];if(!r||r.status!=='ok'||!hash.test(r.binary_sha256))throw Error('Missing matched grep tool '+tool);checkedTiming(r,receipt.methodology.samples);}
 return {w,results};
}
const originalVariantIds=['small-mixed','large-mixed','dense','sparse','no-match','shift-to-dense','shift-to-sparse','variable-length'];
const additionalVariantIds=['small-sparse','small-no-match','small-dense','large-no-match','stdin-mixed'];
export function validateGrepVerification(primary,confirmation,variants){
 const first=grepStandardRow(primary),second=grepStandardRow(confirmation);
 if(primary.mikasa_revision!==confirmation.mikasa_revision||primary.baseline_mikasa_revision!==confirmation.baseline_mikasa_revision||first.w.input_sha256!==second.w.input_sha256||first.w.expected_output_sha256!==second.w.expected_output_sha256||primary.methodology.rows!==confirmation.methodology.rows)throw Error('Grep repeat is not comparable');
 if(variants?.schema_version!==1||variants.mikasa_revision!==primary.mikasa_revision||variants.baseline_mikasa_revision!==primary.baseline_mikasa_revision||!Number.isSafeInteger(variants.methodology?.samples)||variants.methodology.samples<1||!Array.isArray(variants.workloads))throw Error('Invalid supplemental grep receipt');
 const ids=new Set(variants.workloads.map(w=>w.id));
 const required=primary.methodology.mikasa_grep_parallelism?.sequential_block_bytes?[...originalVariantIds,...additionalVariantIds]:originalVariantIds;
 if(ids.size!==variants.workloads.length||ids.size!==required.length||!required.every(id=>ids.has(id)))throw Error('Incomplete or duplicate grep variant fixtures');
 for(const tool of grepTools){if(first.results[tool].binary_sha256!==second.results[tool].binary_sha256||first.results[tool].binary_sha256!==variants.tools?.[tool]?.binary_sha256)throw Error('Grep binary identity mismatch '+tool);}
 for(const w of variants.workloads){if(!w.id||!Number.isSafeInteger(w.input_bytes)||w.input_bytes<1||!Number.isSafeInteger(w.output_bytes)||w.output_bytes<0||!hash.test(w.input_sha256)||!hash.test(w.output_sha256)||!Number.isSafeInteger(w.rows)||!Number.isSafeInteger(w.matches)||w.matches<0||w.matches>w.rows||w.exit_status!==(w.matches===0?1:0)||(required.length>8&&w.input_mode!==(w.id==='stdin-mixed'?'stdin':'file')))throw Error('Invalid grep variant fixture');for(const tool of grepTools)checkedTiming(w.results?.[tool],variants.methodology.samples);}
 return {first,second,variants,samples:[primary.methodology.samples,confirmation.methodology.samples]};
}
const variantTitles={
 'small-mixed':['Small file · mixed','Arquivo pequeno · misto'],'small-sparse':['Small file · sparse','Arquivo pequeno · esparso'],'small-no-match':['Small file · no matches','Arquivo pequeno · sem correspondências'],'small-dense':['Small file · dense','Arquivo pequeno · denso'],'large-mixed':['Large file · mixed','Arquivo grande · misto'],'large-no-match':['Large file · no matches','Arquivo grande · sem correspondências'],dense:['Dense matches','Correspondências densas'],sparse:['Sparse matches','Correspondências esparsas'],'no-match':['No matches','Sem correspondências'],'shift-to-dense':['Sparse → dense','Esparso → denso'],'shift-to-sparse':['Dense → sparse','Denso → esparso'],'variable-length':['Variable record length','Registros de tamanho variável'],'stdin-mixed':['Standard input · mixed','Entrada padrão (stdin) · mista']
};
const httpReceipts=['http1-2026-12-27.json','http2-2026-12-30.json','http3-2026-12-27.json'];
export function renderHttpBenchmark(data,pt=false){
 if(Array.isArray(data))return data.map((entry,i)=>{
  if(entry&&(entry.protocol??1)!==i+1)throw Error('Wrong HTTP protocol');
  return renderHttpBenchmark(entry,pt);
 }).join('');
 if(!data)return '';
 if(data.reference_only||!Number.isSafeInteger(data.samples)||data.samples<1||data.timed!==1000||data.warmup!==100)throw Error('Invalid HTTP receipt');
 const protocol=data.protocol??1;
 const secure=protocol!==1;
 if(secure&&(![2,3].includes(protocol)||!data.single_connection||!hash.test(data.server?.sha256)||!hash.test(data.root?.sha256)))throw Error('Invalid secure HTTP receipt');
 const httpReceipt=httpReceipts[protocol-1];
 const sizes=[64,4096,65536];
 const names=['Mikasa Native AOT','Native AOT send','Mikasa Astra VM','Astra VM send','Mikasa Precise','Blood Reactor','C libcurl','Python http.client'].filter(name=>!secure||!['Blood Reactor','Python http.client'].includes(name));
 const rows=names.map(name=>{
  const binary=data.executables?.[name];
  if(!validSize(binary?.bytes)||!hash.test(binary?.sha256))throw Error('Missing HTTP executable metadata for '+name);
  const cells=sizes.map(size=>{
   const series=data.cases?.[size], runs=series?.runs?.[name];
   if(!Array.isArray(runs)||runs.length!==data.samples||runs.some(r=>!Number.isFinite(r.ns_per_get)||r.ns_per_get<=0))throw Error('Invalid HTTP samples for '+name);
   if(name.includes('Native AOT')&&runs.some(r=>!validSize(r.guest_elf?.bytes)||!hash.test(r.guest_elf?.sha256)))throw Error('Missing native guest metadata for '+name);
   const sorted=runs.map(r=>r.ns_per_get).sort((a,b)=>a-b), mid=(sorted.length-1)/2;
   const median=(sorted[Math.floor(mid)]+sorted[Math.ceil(mid)])/2;
   if(median!==series.median_ns?.[name])throw Error('Invalid HTTP median for '+name);
   const value=fmt(median/1000,pt);
   const fastest=names.every(other=>median<=series.median_ns[other]);
   return '<td>'+(fastest?'<strong>'+value+'</strong>':value)+'</td>';
  });
  const label=name==='Mikasa Precise'?(pt?'Mikasa · Rust gerado':'Mikasa · generated Rust'):name==='Mikasa Astra VM'?'Astra VM':name;
  return '<tr><th scope="row">'+label+'</th>'+cells.join('')+'</tr>';
 });
 const deltas=sizes.map((size,i)=>{
   const values=data.cases[size].median_ns;
   const percent=100*(values['Mikasa Native AOT']/values['Mikasa Precise']-1);
   return ['64 B','4 KiB','64 KiB'][i]+' '+(percent>0?'+':'')+fmt(percent,pt)+'%';
 });
 const summary=(pt?'Latência do AOT nativo em relação ao Rust gerado (negativo é melhor)':'Native AOT latency relative to generated Rust (negative is better)')+' · '+deltas.join(' · ');
 const version=['','1.1','2','3'][protocol];
 const title='HTTP/'+version;
 const medium=secure?(protocol===3?'QUIC · TLS 1.3':'TCP · TLS'):'TCP';
 const id=secure?'http'+version+'-loopback':'http-loopback';
 const intro=pt?'Mediana em µs por GET sequencial local. O menor tempo de cada coluna aparece em negrito. Cada uma das '+data.samples+' rodadas usa 100 requisições de aquecimento e 1.000 medidas na mesma conexão.':'Median µs per sequential loopback GET. The lowest time in each column is bold. Each of the '+data.samples+' rounds uses 100 warm-up requests and 1,000 timed requests on one connection.';
 const note=pt?'A VM e o AOT nativo usam send_checked(200). As linhas send incluem consulta e fechamento da resposta. O AOT executa um ELF x86-64 e chama o serviço do hospedeiro. A espera ativa pode consumir mais CPU.':'VM and Native AOT use send_checked(200). The send rows include response inspection and close. AOT runs an x86-64 ELF and calls its host service. Brief polling can increase CPU use.';
 const variant=protocol===3?(pt?' O cliente C usa a compilação libcurl-impersonate com QUIC.':' The C client uses the QUIC-enabled libcurl-impersonate build.'):'';
 const method=secure?(pt?'O servidor confere a conexão e a versão a cada GET. O tempo exclui a negociação inicial. Esta série usa um servidor diferente do teste HTTP/1.1. Blood e Python só foram medidos em HTTP/1.1.':'The server checks the connection and version on every GET. The initial handshake is excluded. The HTTP/1.1 fixture uses a different server. Blood and Python were only measured on HTTP/1.1.'):'';
 return '<section class="cli-bench-content"><h2 id="'+id+'">@http · '+title+'</h2><p>'+medium+' · '+intro+'</p><div class="table-scroll"><table><thead><tr><th scope="col">'+(pt?'Cliente':'Client')+'</th><th scope="col">64 B</th><th scope="col">4 KiB</th><th scope="col">64 KiB</th></tr></thead><tbody>'+rows.join('')+'</tbody></table></div><p>'+summary+'</p><p>'+note+' '+method+variant+' '+esc((data.versions?.libcurl??'').split(' ').slice(0,protocol===1?2:1).join(' '))+' · '+esc(data.cpu)+' · '+esc(data.platform)+'</p><p><a href="https://github.com/liy77/mikasa/tree/main/scripts/benchmarks/http">'+(pt?'Reproduzir':'Reproduce')+'</a> · <a href="'+grepVerificationSource+httpReceipt+'">'+(pt?'Amostras e binários medidos':'Samples and executable metadata')+'</a></p></section>';
}

const grepVerificationSource='https://github.com/liy77/mikasa/blob/main/docs/benchmarks/';
function renderGrepTable(rows,pt,caption,sdk=false){
 const competitors=grepTools.slice(0,3);
 const titles={mikasa:sdk==='compact'?(pt?'Mikasa compacto':'Mikasa compact'):sdk===true?'Mikasa SDK':'Mikasa',bgrep:'Blood',ripgrep:'ripgrep'};
 return '<div class="table-scroll" role="region" tabindex="0" aria-label="'+esc(caption)+'"><table class="results grep-verification-table"><caption>'+esc(caption)+'</caption><thead><tr><th scope="col">'+(pt?'Carga':'Workload')+'</th>'+competitors.map(tool=>'<th scope="col"><span class="bench-heading">'+benchmarkMark(tool)+titles[tool]+'</span></th>').join('')+'</tr></thead><tbody>'+rows.map(({label,meta,results})=>{
  const best=Math.min(...competitors.map(tool=>results[tool].median_ms));
  return '<tr><th scope="row">'+esc(label)+'<span class="grep-workload-meta">'+esc(meta)+'</span></th>'+competitors.map(tool=>{const r=results[tool],win=r.median_ms===best;return '<td'+(sdk==='compact'?' data-median="'+r.median_ms+'" data-p95="'+r.p95_ms+'"':'')+(win?' class="bench-fastest"':'')+'>'+duration(r.median_ms,pt)+'<small>p95 '+duration(r.p95_ms,pt)+'</small><small>'+binarySize(r.binary_size_bytes,pt)+'</small>'+(win?'<span class="bench-delta">'+(pt?'Menor mediana':'Lowest median')+'</span>':'')+'</td>';}).join('')+'</tr>';
 }).join('')+'</tbody></table></div>';
}

// A separate, current compact host-tool frontend measurement. Never
// mix its cloud timing or frontend size with the full compiler/WSL2 receipts.
const compactProvenanceFile='grep-compact-optimization-round3-provenance-2026-12-25.json';
const previousStaticProvenanceFile='grep-compact-optimization-round2-provenance-2026-12-25.json';
const legacyCompactProvenanceFile='grep-compact-provenance-2026-12-25.json';
const compactTools=['mikasa','bgrep','ripgrep'];
function compactIdentity(provenance){
 const candidate=provenance?.candidate_binary;
 return {
  staticCrt:provenance?.profile==='linux-static-crt',
  candidateSha:candidate?.sha256??candidate?.binary_sha256,
  candidateSize:candidate?.size_bytes??candidate?.binary_size_bytes,
  coreSha:provenance?.core_sha256??provenance?.sibling_core?.core_sha256,
  coreSize:provenance?.core_size_bytes??provenance?.sibling_core?.core_size_bytes,
 };
}
export function validateCompactGrep(provenance,rounds){
 const profile=compactIdentity(provenance);
 if(provenance?.schema_version!==1||!Array.isArray(provenance.selected)||provenance.selected.length!==2||rounds?.length!==2||!hash.test(profile.candidateSha??'')||!validSize(profile.candidateSize)||!hash.test(profile.coreSha??'')||!validSize(profile.coreSize))throw Error('Invalid compact grep provenance');
 if(profile.staticCrt&&(!provenance.build?.includes('+crt-static')||!provenance.build?.includes('--target x86_64-unknown-linux-gnu')))throw Error('Missing static CRT build provenance');
 const ids=[...originalVariantIds,...additionalVariantIds];
 for(const r of rounds){
  if(r?.schema_version!==1||!Number.isSafeInteger(r.methodology?.samples)||r.methodology.samples<1||!r.methodology.process_wait?.startsWith('blocking')||r.baseline_mikasa_revision!==provenance.base_revision||r.methodology.derived_frontend?.core_sha256!==profile.coreSha||r.methodology.derived_frontend?.core_size_bytes!==profile.coreSize||r.tools?.mikasa?.binary_sha256!==profile.candidateSha||r.tools?.mikasa?.binary_size_bytes!==profile.candidateSize||r.workloads?.length!==ids.length||new Set(r.workloads.map(w=>w.id)).size!==ids.length)throw Error('Invalid compact grep receipt');
  for(const tool of [...compactTools,'baseline_mikasa']){const v=r.tools?.[tool];if(!hash.test(v?.binary_sha256??'')||!validSize(v?.binary_size_bytes))throw Error('Missing compact executable size: '+tool);}
  if(r.tools.baseline_mikasa.binary_sha256!==provenance.baseline_binary?.sha256||r.tools.baseline_mikasa.binary_size_bytes!==provenance.baseline_binary?.size_bytes)throw Error('Compact baseline identity mismatch');
  if(profile.staticCrt)for(const tool of ['bgrep','ripgrep'])if(r.tools[tool].binary_sha256!==provenance.competitors?.[tool]?.binary_sha256||r.tools[tool].binary_size_bytes!==provenance.competitors?.[tool]?.binary_size_bytes)throw Error('Compact rival identity mismatch '+tool);
  for(const w of r.workloads){
   if(!ids.includes(w.id)||!hash.test(w.input_sha256)||!hash.test(w.output_sha256)||!validSize(w.input_bytes)||!Number.isSafeInteger(w.matches)||w.matches<0||w.exit_status!==(w.matches===0?1:0))throw Error('Invalid compact grep fixture');
   for(const tool of [...compactTools,'baseline_mikasa'])checkedTiming(w.results?.[tool],r.methodology.samples);
  }
 }
 if(rounds[0].environment?.filesystem!==rounds[1].environment?.filesystem)throw Error('Compact grep filesystem changed between rounds');
 for(const tool of [...compactTools,'baseline_mikasa'])if(rounds[0].tools[tool].binary_sha256!==rounds[1].tools[tool].binary_sha256||rounds[0].tools[tool].binary_size_bytes!==rounds[1].tools[tool].binary_size_bytes)throw Error('Compact grep binary identity changed');
 for(const w of rounds[0].workloads){const same=rounds[1].workloads.find(v=>v.id===w.id);if(!same||w.input_sha256!==same.input_sha256||w.output_sha256!==same.output_sha256||w.exit_status!==same.exit_status||w.matches!==same.matches||w.input_bytes!==same.input_bytes)throw Error('Compact grep fixture changed between rounds');}
 return {provenance,rounds};
}
async function readCompactGrep(dir,filename){
 let provenance;try{provenance=JSON.parse(await readFile(join(dir,filename),'utf8'));}catch(e){if(e.code==='ENOENT')return null;throw e;}
 const rounds=await Promise.all(provenance.selected.map(async name=>{const bytes=await readFile(join(dir,name));if(createHash('sha256').update(bytes).digest('hex')!==provenance.receipts?.[name])throw Error('Compact receipt hash mismatch '+name);return JSON.parse(bytes.toString('utf8'));}));
 return validateCompactGrep(provenance,rounds);
}
async function loadCompactGrep(dir){
 const profiles=(await Promise.all([compactProvenanceFile,previousStaticProvenanceFile,legacyCompactProvenanceFile].map(name=>readCompactGrep(dir,name)))).filter(Boolean);
 return profiles.length?{...profiles[0],history:profiles.slice(1)}:null;
}
const compactWins=r=>r.workloads.filter(w=>w.results.mikasa.median_ms<Math.min(w.results.bgrep.median_ms,w.results.ripgrep.median_ms)).length;
const compactResults=r=>r.workloads.map(w=>({label:variantTitles[w.id]?.[0]??w.id,meta:formatBytes(w.input_bytes),results:Object.fromEntries(compactTools.map(tool=>[tool,{...w.results[tool],binary_size_bytes:r.tools[tool].binary_size_bytes}]))}));
export function renderCompactGrep(compact,pt=false,library=false,historical=false){
 if(!compact)return '';
 const {provenance,rounds}=validateCompactGrep(compact.provenance,compact.rounds);
 const profile=compactIdentity(provenance),sizes=rounds[0].tools,filesystem=rounds[0].environment?.filesystem??'unknown';
 const summary=pt?'Frontend compacto de grep no Linux x86-64 ('+filesystem+'). Menor mediana que Blood e ripgrep em '+compactWins(rounds[0])+'/13 na primeira rodada e '+compactWins(rounds[1])+'/13 na segunda. Saída e status conferidos em todos os casos. Não demonstramos ganho universal.':'Compact grep frontend on Linux x86-64 ('+filesystem+'). Lower median than Blood and ripgrep in '+compactWins(rounds[0])+'/13 cases in round one and '+compactWins(rounds[1])+'/13 in round two. Every output and exit status was verified. These are not universal wins.';
 const profileNote=profile.staticCrt?(pt?'Perfil Linux com runtime C vinculado estaticamente (CRT estática), otimizações de partições e leitura esparsa. O frontend dinâmico é um perfil diferente, não misturado nestas tabelas.':'Linux static C runtime (static CRT) profile, with partition and sparse-read optimizations. The dynamic frontend is a separate profile, not mixed into these tables.'):'';
 const scope=pt?'O grep usa o frontend de '+formatBytes(sizes.mikasa.binary_size_bytes,true)+', menor que Blood ('+formatBytes(sizes.bgrep.binary_size_bytes,true)+') e ripgrep ('+formatBytes(sizes.ripgrep.binary_size_bytes,true)+'). O compilador associado, não usado na medição do grep, tem '+formatBytes(profile.coreSize,true)+'. Não é o SDK inteiro nem um executável AOT independente.':'Grep uses the '+formatBytes(sizes.mikasa.binary_size_bytes)+' frontend, smaller than Blood ('+formatBytes(sizes.bgrep.binary_size_bytes)+') and ripgrep ('+formatBytes(sizes.ripgrep.binary_size_bytes)+'). The separate compiler core, not timed here, is '+formatBytes(profile.coreSize)+'. This is not the complete SDK or a freestanding AOT executable.';
 const lastNoMatch=rounds[1].workloads.find(w=>w.id==='large-no-match'),delta=lastNoMatch.results.mikasa.median_ms-lastNoMatch.results.bgrep.median_ms;
 const closeLoss=profile.staticCrt&&delta>0?(pt?'Na repetição, Blood teve mediana '+delta.toLocaleString('pt-BR',{minimumFractionDigits:3,maximumFractionDigits:3})+' ms menor no arquivo grande sem correspondências. Essa diferença é uma perda medida, não uma vitória.':'In the repeat, Blood had a '+delta.toLocaleString('en-US',{minimumFractionDigits:3,maximumFractionDigits:3})+' ms lower median for the large no-match input. That measured difference is a loss, not a win.'):'';
 const noMatchImprovement=provenance.optimization_round===3?(pt?'Leitura esparsa: blocos de 256 KiB e a thread principal processa a primeira faixa. No arquivo grande sem correspondências, a mediana foi '+duration(rounds[0].workloads.find(w=>w.id==='large-no-match').results.mikasa.median_ms,true)+' e '+duration(lastNoMatch.results.mikasa.median_ms,true)+' nas duas rodadas. São vitórias nas 13 cargas medidas, não uma garantia geral.':'Sparse scan: 256 KiB buffers and the caller handles the first stripe. The large no-match median was '+duration(rounds[0].workloads.find(w=>w.id==='large-no-match').results.mikasa.median_ms,false)+' and '+duration(lastNoMatch.results.mikasa.median_ms,false)+' in the two rounds. These wins cover the 13 measured workloads, not a universal guarantee.'):'';
 const tables=rounds.map((r,i)=>{const rows=compactResults(r).map((w,j)=>({...w,label:variantTitles[r.workloads[j].id]?.[pt?1:0]??r.workloads[j].id,meta:formatBytes(r.workloads[j].input_bytes,pt)+' · '+Number(r.workloads[j].matches).toLocaleString(pt?'pt-BR':'en-US')+(pt?' linhas':' matches')}));return renderGrepTable(rows,pt,(pt?'Rodada ':'Round ')+(i+1)+' · '+r.methodology.samples+(pt?' amostras; mediana e p95':' samples; median and p95'),'compact');}).join('');
 const filename=profile.staticCrt?(provenance.optimization_round===3?compactProvenanceFile:previousStaticProvenanceFile):legacyCompactProvenanceFile;
 const title=historical?(profile.staticCrt?(pt?'CRT estática — referência histórica':'Static CRT — historical reference'):(pt?'Frontend dinâmico — referência histórica':'Dynamic frontend — historical reference')):(pt?'Grep compacto — medição atual':'Compact grep — current measurement');
 const section='<section id="'+(historical?(profile.staticCrt?'compact-grep-legacy-static':'compact-grep-legacy'):'compact-grep')+'" class="cli-bench-content" data-compact-grep><h2'+(library&&!historical?' id="library-benchmark"':'')+'>'+title+'</h2><p>'+esc(summary)+'</p>'+(library||historical?'':'<details class="cli-bench-method bench-profile"><summary>'+(pt?'Ambiente, binários e método':'Environment, binaries and method')+'</summary>')+(profileNote?'<p>'+esc(profileNote)+'</p>':'')+'<p>'+esc(scope)+'</p>'+(closeLoss?'<p class="cli-bench-note">'+esc(closeLoss)+'</p>':'')+(noMatchImprovement?'<p class="cli-bench-note">'+esc(noMatchImprovement)+'</p>':'')+(library||historical?'':'</details>')+tables+'<p class="cli-bench-note">'+provenance.selected.map((name,i)=>'<a href="'+grepVerificationSource+esc(name)+'">'+(pt?'Dados da rodada ':'Round ')+(i+1)+(pt?'':' receipt')+'</a>').join(' · ')+' · <a href="'+grepVerificationSource+filename+'">'+(pt?'Proveniência, alternativas rejeitadas e hashes':'Provenance, rejected alternatives and hashes')+'</a></p></section>';
 const history=Array.isArray(compact.history)?compact.history:compact.history?[compact.history]:[];
 return section+(!historical?history.map(old=>'<details class="cli-bench-method"><summary>'+(compactIdentity(old.provenance).staticCrt?(pt?'CRT estática: somente referência histórica':'Static CRT: historical reference only'):(pt?'Frontend dinâmico: somente referência histórica':'Dynamic frontend: historical reference only'))+'</summary>'+renderCompactGrep(old,pt,false,true)+'</details>').join(''):'');
}
const historicalGrep=(inner,pt)=>inner?'<details id="historical-grep-profiles" class="cli-bench-method" data-grep-history><summary>'+(pt?'Histórico de grep: outros executáveis e rodadas (somente referência)':'Grep history: other executables and rounds (reference only)')+'</summary>'+inner+'</details>':'';

export function renderStandaloneGrep(receipt,pt=false){
 if(!receipt)return '';
 const ids=new Set(receipt.workloads?.map(w=>w.id));
 if(receipt.schema_version!==1||ids.size!==13||receipt.workloads.length!==13||![...originalVariantIds,...additionalVariantIds].every(id=>ids.has(id)))throw Error('Invalid standalone grep receipt');
 for(const w of receipt.workloads){if(!hash.test(w.input_sha256)||!hash.test(w.output_sha256)||w.exit_status!==(w.matches===0?1:0))throw Error('Invalid standalone grep fixture');for(const tool of grepTools)checkedTiming(w.results?.[tool],receipt.methodology.samples);}
 const wins=receipt.workloads.filter(w=>w.results.mikasa.median_ms<w.results.bgrep.median_ms).length;
 const rows=receipt.workloads.map(w=>({label:variantTitles[w.id]?.[pt?1:0]??w.id,meta:formatBytes(w.input_bytes,pt)+'',results:w.results}));
 return '<section id="standalone-grep" class="cli-bench-content"><h2>'+(pt?'Grep no executável convencional (histórico)':'Grep in the standalone executable (historical)')+'</h2><p>'+(pt?'Mesmo conjunto de 13 cargas, incluindo inicialização. Medianas: Mikasa lidera Blood em ':'Same 13 workloads including process startup. Median results: Mikasa leads Blood in ')+wins+'/13'+(pt?'. Os resultados variam por máquina e rodada.':'. Results vary by host and run.')+'</p>'+renderGrepTable(rows,pt,pt?'Mikasa convencional · 40 amostras':'Standalone Mikasa · 40 samples','standalone')+'<p class="cli-bench-note"><a href="'+grepVerificationSource+'grep-standalone-6c.json">'+(pt?'Dados completos':'Full receipt')+'</a></p></section>';
}

const pairedGrepProvenance='grep-paired-49662dc-provenance.json',latestPairedGrepProvenance='grep-paired-73a72e6-provenance.json';
export function validatePairedGrepDiagnostics(provenance,manifest,runs){
 const build=provenance?.build,revision=provenance?.candidate_revision;
 if(provenance?.schema_version!==1||!/^([0-9a-f]{40})$/.test(revision??'')||!build?.sdk_core_identical_to_ordinary||manifest?.core_sha256!==build.ordinary?.binary_sha256||manifest?.files?.mikasa!==build.sdk_frontend?.binary_sha256||!revision.startsWith(manifest?.revision??'INVALID')||!Array.isArray(runs)||runs.length!==provenance.runs?.length)throw Error('Invalid paired grep provenance');
 const ids=[...originalVariantIds,...additionalVariantIds];
 const matchTool=(r,role,expected)=>r.tools?.[role]?.binary_sha256===expected?.binary_sha256&&r.tools?.[role]?.binary_size_bytes===expected?.size_bytes&&hash.test(expected?.binary_sha256??'')&&validSize(expected?.size_bytes);
 const fixtures=(r,run,empty=false)=>{
  const roles=run.roles,keys=[roles.standalone,roles.sdk,...roles.external_rivals,...(roles.relr?[roles.relr]:[])];
  if(r?.schema_version!==1||r.mikasa_revision!==revision||!r.methodology?.process_wait?.startsWith('blocking')||r.methodology.paired_sdk_reference?.manifest_sha256!==provenance.receipts?.[build.sdk_manifest]||r.methodology.paired_sdk_reference?.core_sha256!==manifest.core_sha256||r.methodology.paired_sdk_reference?.frontend_sha256!==manifest.files.mikasa||!Number.isSafeInteger(r.methodology.samples)||r.methodology.samples<1||r.workloads?.length!==(empty?1:13)||new Set(r.workloads.map(w=>w.id)).size!==r.workloads.length||!matchTool(r,roles.standalone,build.ordinary)||!matchTool(r,roles.sdk,build.sdk_frontend)||(roles.relr&&!matchTool(r,roles.relr,build.relr_experiment)))throw Error('Invalid paired grep receipt');
  for(const key of keys){if(!hash.test(r.tools?.[key]?.binary_sha256??'')||!validSize(r.tools?.[key]?.binary_size_bytes))throw Error('Invalid paired binary identity');}
  for(const w of r.workloads){if(!(empty?w.id==='empty-file'&&w.input_bytes===0&&w.matches===0:ids.includes(w.id)&&validSize(w.input_bytes))||!hash.test(w.input_sha256)||!hash.test(w.output_sha256)||!Number.isSafeInteger(w.matches)||w.matches<0||w.exit_status!==(w.matches===0?1:0))throw Error('Invalid paired grep fixture');for(const k of keys)checkedTiming(w.results?.[k],r.methodology.samples);}
 };
 let selected=null;
 for(let i=0;i<runs.length;i++){const run=runs[i],decl=provenance.runs[i];if(run.file!==decl.file||run.startup!==decl.startup||run.roles.standalone!=='mikasa'||run.roles.sdk!=='baseline_mikasa'||run.roles.external_rivals.join(',')!=='bgrep,ripgrep'||(run.roles.relr&&run.roles.relr!=='alternate_mikasa'))throw Error('Invalid paired role mapping');fixtures(run.data,run);fixtures(run.entry,run,true);for(const key of Object.keys(run.data.tools)){if(run.entry.tools?.[key]?.binary_sha256!==run.data.tools[key].binary_sha256||run.entry.tools[key].binary_size_bytes!==run.data.tools[key].binary_size_bytes)throw Error('Paired startup binary mismatch');}if(run.file===provenance.selected){if(selected||!run.selected)throw Error('Invalid selected pair');selected=run;}}
 if(!selected)throw Error('Missing selected paired round');
 for(const run of runs){for(const key of ['bgrep','ripgrep'])if(run.data.tools[key].binary_sha256!==selected.data.tools[key].binary_sha256||run.data.tools[key].binary_size_bytes!==selected.data.tools[key].binary_size_bytes)throw Error('Paired rival identity changed');for(const w of selected.data.workloads){const same=run.data.workloads.find(v=>v.id===w.id);if(!same||w.input_sha256!==same.input_sha256||w.output_sha256!==same.output_sha256||w.input_bytes!==same.input_bytes||w.matches!==same.matches||w.exit_status!==same.exit_status)throw Error('Paired fixture changed');}}
 return {provenance,manifest,runs,selected};
}
async function loadPairedGrepDiagnostics(dir,filename=pairedGrepProvenance){
 let provenance;try{provenance=JSON.parse(await readFile(join(dir,filename),'utf8'));}catch(e){if(e.code==='ENOENT')return null;throw e;}
 const verified=async name=>{if(!/^[a-z0-9_.-]+\.json$/.test(name))throw Error('Invalid paired receipt name');const raw=await readFile(join(dir,name));if(createHash('sha256').update(raw).digest('hex')!==provenance.receipts?.[name])throw Error('Paired receipt hash mismatch '+name);return JSON.parse(raw.toString('utf8'));};
 const manifest=await verified(provenance.build.sdk_manifest),runs=await Promise.all(provenance.runs.map(async r=>({...r,data:await verified(r.file),entry:await verified(r.startup)})));
 const paired=validatePairedGrepDiagnostics(provenance,manifest,runs);paired.filename=filename;paired.current=filename===latestPairedGrepProvenance;
 if(provenance.upstream_ab){
  const a=provenance.upstream_ab,ab=await verified(a.file),entry=await verified(a.startup),loader=await verified(provenance.entry_analysis.diagnostic_file);
  if(ab.mikasa_revision!==provenance.candidate_revision||ab.baseline_mikasa_revision!==a.baseline_revision||ab.workloads.length!==13||ab.tools.mikasa.binary_sha256!==manifest.core_sha256||ab.tools.alternate_mikasa.binary_sha256!==manifest.files.mikasa||ab.tools.baseline_mikasa.binary_sha256!==a.baseline_binary_sha256||ab.tools.baseline_mikasa.binary_size_bytes!==a.baseline_size_bytes||entry.workloads.length!==1||entry.workloads[0].id!=='empty-file'||entry.workloads[0].exit_status!==1)throw Error('Invalid upstream paired experiment');
  for(const w of ab.workloads){const base=paired.selected.data.workloads.find(v=>v.id===w.id);if(!base||w.input_sha256!==base.input_sha256||w.output_sha256!==base.output_sha256||w.exit_status!==base.exit_status)throw Error('Upstream A/B fixture mismatch');for(const k of Object.keys(ab.tools))checkedTiming(w.results[k],ab.methodology.samples);}
  for(const k of Object.keys(ab.tools)){if(entry.tools[k]?.binary_sha256!==ab.tools[k].binary_sha256)throw Error('Upstream startup identity mismatch');checkedTiming(entry.workloads[0].results[k],entry.methodology.samples);}
  for(const k of ['ordinary_upstream','ordinary_candidate','ordinary_relr','sdk_candidate','blood','ripgrep'])checkedTiming(loader.results[k],loader.methodology.samples);
  const improvements=ab.workloads.filter(w=>w.results.mikasa.median_ms<w.results.baseline_mikasa.median_ms).length;if(improvements!==a.improved_medians)throw Error('Upstream A/B summary mismatch');
  paired.supplements={ab,entry,loader,improvements};
 }
 if(provenance.static_crt_experiment){
  const e=provenance.static_crt_experiment,data=await verified(e.file),entry=await verified(e.startup),diagnostic=await verified(e.startup_diagnostic);
  const keys=['mikasa','baseline_mikasa','alternate_mikasa','bgrep','ripgrep'];
  if(e.adopted!==false||e.revision!==provenance.candidate_revision||data.mikasa_revision!==e.revision||data.workloads.length!==13||data.tools.mikasa.binary_sha256!==manifest.core_sha256||data.tools.baseline_mikasa.binary_sha256!==manifest.files.mikasa||data.tools.alternate_mikasa.binary_sha256!==e.binary_sha256||data.tools.alternate_mikasa.binary_size_bytes!==e.size_bytes||entry.workloads.length!==1||entry.workloads[0].id!=='empty-file'||entry.workloads[0].exit_status!==1)throw Error('Invalid static ordinary experiment');
  for(const k of ['bgrep','ripgrep'])if(data.tools[k]?.binary_sha256!==paired.selected.data.tools[k].binary_sha256)throw Error('Static rival changed');
  for(const w of data.workloads){const base=paired.selected.data.workloads.find(v=>v.id===w.id);if(!base||w.input_sha256!==base.input_sha256||w.output_sha256!==base.output_sha256||w.exit_status!==base.exit_status)throw Error('Static fixture mismatch');for(const k of keys)checkedTiming(w.results[k],data.methodology.samples);}
  for(const k of keys){if(entry.tools[k]?.binary_sha256!==data.tools[k].binary_sha256)throw Error('Static startup identity mismatch');checkedTiming(entry.workloads[0].results[k],entry.methodology.samples);}
  for(const k of Object.keys(diagnostic.results))checkedTiming(diagnostic.results[k],diagnostic.methodology.samples);
  const improved=data.workloads.filter(w=>w.results.alternate_mikasa.median_ms<w.results.mikasa.median_ms).length,both=data.workloads.filter(w=>w.results.alternate_mikasa.median_ms<Math.min(w.results.bgrep.median_ms,w.results.ripgrep.median_ms)).length;
  if(improved!==e.summary.static_improved_vs_default||both!==e.summary.ordinary_static.median_vs_both)throw Error('Static result summary mismatch');
  paired.staticExperiment={e,data,entry,diagnostic,improved,both};
 }
 return paired;
}
export function renderPairedGrepDiagnostics(paired,pt=false){
 if(!paired)return '';
 const {provenance,runs,selected}=validatePairedGrepDiagnostics(paired.provenance,paired.manifest,paired.runs);
 const stats=(run,key)=>{const w=run.data.workloads;return [w.filter(v=>v.results[key].median_ms<v.results.bgrep.median_ms).length,w.filter(v=>v.results[key].median_ms<Math.min(v.results.bgrep.median_ms,v.results.ripgrep.median_ms)).length];};
 const roleLabel=role=>role==='standalone'?(pt?'Executável convencional':'Standalone executable'):role==='sdk'?'SDK':(pt?'Experimento RELR (não adotado)':'RELR experiment (not adopted)');
 const table=(run,role)=>{const key=run.roles[role],data=run.data,rows=data.workloads.map(w=>({label:variantTitles[w.id]?.[pt?1:0]??w.id,meta:formatBytes(w.input_bytes,pt)+' · '+Number(w.matches).toLocaleString(pt?'pt-BR':'en-US')+(pt?' linhas':' matches'),results:Object.fromEntries([['mikasa',key],['bgrep','bgrep'],['ripgrep','ripgrep']].map(([k,source])=>[k,{...w.results[source],binary_size_bytes:data.tools[source].binary_size_bytes}]))}));const [blood,both]=stats(run,key);return '<div data-paired-profile="'+role+'"><p>'+esc(roleLabel(role)+' · '+blood+'/13 '+(pt?'contra Blood, ':'vs Blood, ')+both+'/13 '+(pt?'contra ambos':'vs both'))+'</p>'+renderGrepTable(rows,pt,roleLabel(role)+' · '+data.methodology.samples+(pt?' amostras':' samples'),role==='sdk')+'</div>';};
 const startup=run=>{const r=run.entry.workloads[0].results,roles=['standalone','sdk',...(run.roles.relr?['relr']:[])];return '<p class="cli-bench-note">'+(pt?'Arquivo vazio: proxy de entrada e saída do processo, não apenas tempo do scanner. ':'Empty file: process entry/exit proxy, not scanner-only time. ')+roles.map(role=>esc(roleLabel(role))+': '+duration(r[run.roles[role]].median_ms,pt)).join(' · ')+' · Blood: '+duration(r.bgrep.median_ms,pt)+' · ripgrep: '+duration(r.ripgrep.median_ms,pt)+'. <a href="'+grepVerificationSource+esc(run.startup)+'">'+(pt?'Dados completos':'Full receipt')+'</a>.</p>';};
 const main=run=>table(run,'standalone')+table(run,'sdk')+(run.roles.relr?table(run,'relr'):'')+startup(run);
 const [ordinary,bothOrdinary]=stats(selected,selected.roles.standalone),[sdk,bothSdk]=stats(selected,selected.roles.sdk);
 const summary=pt?(paired.current?'Medição pareada WSL2 do pacote completo na revisão ':'Investigação pareada WSL2 na revisão experimental ')+provenance.candidate_revision.slice(0,7)+', vinculada a essa revisão e não a futuras alterações do HEAD. O binário completo e o SDK instalado usaram a mesma revisão e as mesmas cargas; saídas e status conferidos. Na rodada selecionada, convencional '+ordinary+'/13 contra Blood ('+bothOrdinary+'/13 contra ambos), SDK '+sdk+'/13 contra Blood ('+bothSdk+'/13 contra ambos). Resultados variam por máquina e rodada.':(paired.current?'Paired WSL2 measurement of the complete package at revision ':'Paired WSL2 investigation at experimental revision ')+provenance.candidate_revision.slice(0,7)+', pinned to that revision, not later changes to HEAD. The full executable and installed SDK share the same source and workloads; outputs and exit status verified. Selected round: standalone '+ordinary+'/13 vs Blood ('+bothOrdinary+'/13 vs both), SDK '+sdk+'/13 vs Blood ('+bothSdk+'/13 vs both). Results vary by host and run.';
 const contention=run=>pt?(run.contention_pt??(/no (?:windows |external )?(?:cargo|external cargo)/i.test(run.contention??'')?'Nenhuma compilação externa observada no início; uso da CPU não monitorado continuamente.':'Condições da medição descritas no recibo; concorrência de recursos pode afetar a latência.')):run.contention;
 const repeats=runs.filter(r=>r!==selected).map(run=>'<details class="cli-bench-method" data-paired-repeat="'+esc(run.file)+'"><summary>'+esc((run.roles.relr?(pt?'Experimento de link RELR, não adotado':'RELR link experiment, not adopted'):(pt?'Repetição pareada':'Paired repeat'))+' · '+run.data.methodology.samples+(pt?' amostras':' samples'))+'</summary><p>'+esc(contention(run))+'</p>'+main(run)+'<p><a href="'+grepVerificationSource+esc(run.file)+'">'+(pt?'Recibo bruto':'Raw receipt')+'</a>.</p></details>').join('');
 const ab=paired.supplements,extra=ab?'<details class="cli-bench-method"><summary>'+(pt?'Diagnóstico de inicialização e comparação interna':'Startup and internal A/B diagnosis')+'</summary><p>'+esc((pt?'No A/B com compilação externa, o candidato melhorou ':'During external compilation, candidate improved ')+ab.improvements+'/13 '+(pt?'medianas contra a versão de base. Em 100 amostras do arquivo vazio, a base levou ':'medians against the upstream baseline. In 100 empty-file samples, baseline took ')+duration(ab.loader.results.ordinary_upstream.median_ms,pt)+(pt?', o candidato ':', candidate ')+duration(ab.loader.results.ordinary_candidate.median_ms,pt)+(pt?' e o SDK ':', and the SDK ')+duration(ab.loader.results.sdk_candidate.median_ms,pt)+(pt?'. O resultado não demonstra melhora universal; nenhuma versão histórica entra no ranking.':'. This does not prove universal improvement; historical versions are not competitors.'))+'</p><p><a href="'+grepVerificationSource+esc(provenance.upstream_ab.file)+'">'+(pt?'A/B completo':'Full A/B')+'</a> · <a href="'+grepVerificationSource+esc(provenance.entry_analysis.diagnostic_file)+'">'+(pt?'Diagnóstico do loader':'Loader diagnostic')+'</a>.</p></details>':'';
 const st=paired.staticExperiment,staticSection=st?(()=>{const {e,data,diagnostic,improved,both}=st,rows=data.workloads.map(w=>({label:variantTitles[w.id]?.[pt?1:0]??w.id,meta:formatBytes(w.input_bytes,pt),results:Object.fromEntries([['mikasa','alternate_mikasa'],['bgrep','bgrep'],['ripgrep','ripgrep']].map(([k,v])=>[k,{...w.results[v],binary_size_bytes:data.tools[v].binary_size_bytes}]))}));const from=diagnostic.results.ordinary_default.median_ms,to=diagnostic.results.ordinary_static.median_ms,change=fmt((1-to/from)*100,pt);
 return '<details class="cli-bench-method" data-static-ordinary><summary>'+(pt?'Executável convencional static-PIE (experimental, não adotado)':'Standalone static-PIE (experimental, not adopted)')+'</summary><p>'+esc(pt?'Binário completo, sem SDK: melhorou '+improved+'/13 medianas frente à versão convencional dinâmica e venceu ambos os rivais em '+both+'/13. Medição formal com compilação externa; teste local de FFI e TCP passou, mas não garante compatibilidade geral de NSS ou bibliotecas dinâmicas.':'Full executable without SDK: improved '+improved+'/13 medians versus dynamic standalone and beat both rivals in '+both+'/13. Formal run overlapped an external compilation; local FFI and TCP smoke passed, but general NSS and dynamic-library compatibility is not established.')+'</p><p>'+esc((pt?'Arquivo vazio, 100 amostras: ':'Empty file, 100 samples: ')+duration(from,pt)+' → '+duration(to,pt)+' ('+change+'% '+(pt?'menos tempo':'less time')+'); Blood '+duration(diagnostic.results.blood.median_ms,pt)+'. '+(pt?'Não é uma vitória universal.':'Not a universal win.'))+'</p>'+renderGrepTable(rows,pt,pt?'Static-PIE experimental · 40 amostras':'Experimental static-PIE · 40 samples','standalone')+'<p><a href="'+grepVerificationSource+esc(e.file)+'">'+(pt?'Recibo bruto':'Raw receipt')+'</a> · <a href="'+grepVerificationSource+esc(e.startup_diagnostic)+'">'+(pt?'Inicialização':'Startup')+'</a>.</p></details>';})():'';
 return '<section id="'+(paired.current?'paired-grep-current':'paired-grep-experiment')+'" class="cli-bench-content" data-paired-grep="'+(paired.current?'current':'diagnostic')+'"><h2>'+(paired.current?(pt?'Grep convencional e SDK completo: medição pareada':'Standalone grep and complete SDK: paired measurement'):(pt?'Diagnóstico pareado: convencional e SDK':'Paired diagnostic: standalone and SDK'))+'</h2><p>'+esc(summary)+'</p><p>'+esc(contention(selected))+'</p><details class="cli-bench-method" open><summary>'+(pt?'Rodada selecionada · perfis separados':'Selected round · separate profiles')+'</summary>'+main(selected)+'</details>'+repeats+extra+staticSection+'<p class="cli-bench-note"><a href="'+grepVerificationSource+esc(selected.file)+'">'+(pt?'Recibo selecionado':'Selected raw receipt')+'</a> · <a href="'+grepVerificationSource+(paired.filename??pairedGrepProvenance)+'">'+(pt?'Proveniência, hashes e experimentos':'Provenance, hashes and experiments')+'</a>.</p></section>';
}

const pairedFullDisclosure=(paired,pt)=>paired?'<details id="paired-full-profiles" class="cli-bench-method" data-full-grep-profiles><summary>'+(pt?'Executável convencional e SDK completo: medições separadas':'Standalone executable and full SDK: separate measurements')+'</summary>'+renderPairedGrepDiagnostics(paired,pt)+'</details>':'';

// Keep the measured opt-in SDK separate from the legacy one-file executable.
// The same installed package was timed for every direct tool and delegated
// compiler workload; all original raw receipts remain linked.
export function renderSdkBenchmark(sdk,pt=false,grepOnly=false,historical=false){
 if(!sdk)return '';
 const {primary,variants,delegation,build}=sdk;
 const std=grepStandardRow(primary);
 const wins=variants.workloads.filter(w=>w.results.mikasa.median_ms<Math.min(w.results.bgrep.median_ms,w.results.ripgrep.median_ms)).length;
 const blood=variants.workloads.filter(w=>w.results.mikasa.median_ms<w.results.bgrep.median_ms).length;
 const rows=[{label:pt?'Busca literal padrão':'Standard literal search',meta:primary.methodology.samples+(pt?' amostras':' samples'),results:std.results},...variants.workloads.map(w=>({label:variantTitles[w.id]?.[pt?1:0]??w.id,meta:formatBytes(w.input_bytes,pt)+' · '+Number(w.matches).toLocaleString(pt?'pt-BR':'en-US')+(pt?' linhas':' matches'),results:w.results}))];
 const primaryTable=grepOnly?'':'<div class="table-scroll" tabindex="0" role="region" aria-label="'+(pt?'Quatro operações CLI':'Four CLI workloads')+'"><table class="results"><caption>'+(pt?'SDK leve · quatro operações CLI':'Lightweight SDK · four CLI workloads')+'</caption><thead><tr><th scope="col">'+(pt?'Carga':'Workload')+'</th><th scope="col"><span class="bench-heading">'+benchmarkMark('mikasa')+'Mikasa SDK</span></th><th scope="col"><span class="bench-heading">'+benchmarkMark('blood')+'Blood</span></th><th scope="col">'+(pt?'Ferramenta original':'Original utility')+'</th></tr></thead><tbody>'+primary.workloads.map(w=>{
  const sdk=w.results.find(r=>r.tool==='mikasa'),blood=w.results.find(r=>['bjq','bgrep','bawk'].includes(r.tool)),rival=w.results.find(r=>['jq','ripgrep','gawk'].includes(r.tool));
  const cells=[sdk,blood,rival],min=Math.min(...cells.map(r=>r.median_ms));
  return '<tr><th scope="row">'+esc(pt?labelsPt[w.id]:w.name)+'</th>'+cells.map((r,i)=>'<td'+(r.median_ms===min?' class="bench-fastest"':'')+'>'+duration(r.median_ms,pt)+(i===2?'<small class="bench-heading">'+benchmarkMark(r.tool)+esc(r.label)+'</small>':'')+'<small>p95 '+duration(r.p95_ms,pt)+'</small><small>'+binarySize(r.binary_size_bytes,pt)+'</small></td>').join('')+'</tr>';
 }).join('')+'</tbody></table></div>';
 const compiler=grepOnly?'':'<details class="cli-bench-method"><summary>'+(pt?'Encaminhamento ao compilador · custo adicional':'Compiler delegation · added startup cost')+'</summary><div class="table-scroll" role="region" tabindex="0" aria-label="Compiler delegation"><table class="results"><caption>'+(pt?'Comandos do compilador (não ferramentas diretas)':'Compiler commands (not direct tools)')+'</caption><thead><tr><th scope="col">'+(pt?'Comando':'Command')+'</th><th scope="col"><span class="bench-heading">'+benchmarkMark('mikasa')+'Mikasa SDK</span></th></tr></thead><tbody>'+delegation.workloads.map(w=>{
  const v=w.results.sdk;
  return '<tr><th scope="row">'+esc(w.id)+'</th><td>'+duration(v.median_ms,pt)+'<small>p95 '+duration(v.p95_ms,pt)+'</small></td></tr>';
 }).join('')+'</tbody></table></div></details>';
 return '<section id="'+(historical?'frontend-sdk-initial':'frontend-sdk-benchmarks')+'" class="cli-bench-content" data-'+(historical?'frontend-sdk-initial-benchmark':'frontend-sdk-benchmark')+'><h2>'+(pt?'SDK CLI leve (opcional)':'Lightweight CLI SDK (opt-in)')+'</h2><p>'+(pt?'Pacote real instalado e extraído no Linux WSL2. O frontend de '+fmt(build.sdk.frontend_bytes/1048576,pt)+' MiB executa as ferramentas sem carregar o compilador. Supera Blood em '+blood+' e ambos os concorrentes em '+wins+'. A distribuição convencional continua disponível; comandos de compilação têm custo extra.':'Real installed and extracted SDK on Linux WSL2. The '+fmt(build.sdk.frontend_bytes/1048576,pt)+' MiB frontend runs tools without loading the compiler. It beats Blood in '+blood+' and both rivals in '+wins+'. Standalone remains available; compiler commands have additional startup cost.')+'</p><p><a href="/mikasa/docs/'+(pt?'pt-br/':'')+'frontend-sdk/">'+(pt?'Como construir e usar o SDK':'Build and use the SDK')+'</a>.</p>'+primaryTable+renderGrepTable(rows,pt,pt?'SDK leve · grep padrão e 13 variações':'Lightweight SDK · standard grep and 13 variations',true)+compiler+'<p class="cli-bench-note"><a href="'+grepVerificationSource+'cli-tools-frontend-sdk.json">'+(pt?'CLI primária':'Primary CLI')+'</a> · <a href="'+grepVerificationSource+'grep-frontend-sdk-variants.json">'+(pt?'Cenários de grep':'Grep cases')+'</a> · <a href="'+grepVerificationSource+'frontend-sdk-delegation.json">'+(pt?'Delegação':'Delegation')+'</a> · <a href="'+grepVerificationSource+'frontend-sdk-build.json">'+(pt?'Procedência':'Build provenance')+'</a>.</p></section>';
}

async function loadSdkBenchmark(dir){
 let build;try{build=JSON.parse(await readFile(join(dir,'frontend-sdk-build.json'),'utf8'));}catch(e){if(e.code==='ENOENT')return null;throw e;}
 const verified=async name=>{const bytes=await readFile(join(dir,name));if(createHash('sha256').update(bytes).digest('hex')!==build.receipts?.[name])throw Error('SDK receipt hash mismatch '+name);return JSON.parse(bytes.toString('utf8'));};
 const primary=validateReceipt(await verified('cli-tools-frontend-sdk.json')),variants=await verified('grep-frontend-sdk-variants.json'),delegation=await verified('frontend-sdk-delegation.json');
 const front=build.sdk.manifest.files.mikasa,base=build.baseline_binary.sha256;
 for(const receipt of [primary,variants,delegation])if(receipt.mikasa_revision!==build.source_revision||receipt.baseline_mikasa_revision!==build.baseline_revision)throw Error('SDK revision mismatch');
 if(!build.sdk.package_extracted_before_measurement||variants.tools.mikasa.binary_sha256!==front||variants.tools.baseline_mikasa.binary_sha256!==base||delegation.binary_sha256.sdk!==front||delegation.binary_sha256.baseline!==base)throw Error('SDK executable hash mismatch');
 for(const w of primary.workloads){if(w.baseline_mikasa.binary_sha256!==base||w.results.find(r=>r.tool==='mikasa').binary_sha256!==front||w.baseline_mikasa.status!=='ok'||w.baseline_mikasa.output_sha256!==w.expected_output_sha256)throw Error('SDK primary baseline mismatch');for(const r of [...w.results,w.baseline_mikasa])checkedTiming(r,primary.methodology.samples);}
 const ids=new Set(variants.workloads.map(w=>w.id));if(ids.size!==13||variants.workloads.length!==13||![...originalVariantIds,...additionalVariantIds].every(id=>ids.has(id)))throw Error('Incomplete SDK variants');
 for(const w of variants.workloads){if(!hash.test(w.input_sha256)||!hash.test(w.output_sha256)||w.exit_status!==(w.matches===0?1:0))throw Error('Invalid SDK variant fixture');for(const tool of grepTools)checkedTiming(w.results?.[tool],variants.methodology.samples);}
 for(const w of delegation.workloads)for(const tool of ['sdk','baseline'])checkedTiming(w.results?.[tool],delegation.methodology.samples);
 if(delegation.workloads.length!==6)throw Error('Missing SDK delegation cases');
 return {build,primary,variants,delegation};
}

export function renderSdkScoutBenchmark(scout,pt=false,grepOnly=false){
 if(!scout)return '';
 const {build,runs,primary,delegation}=scout;
 const selected=runs.find(run=>run.file===build.selected);if(!selected)throw Error('Missing selected scout run');
 const stats=run=>{const cases=run.data.workloads;return {both:cases.filter(w=>w.results.mikasa.median_ms<Math.min(w.results.bgrep.median_ms,w.results.ripgrep.median_ms)).length,blood:cases.filter(w=>w.results.mikasa.median_ms<w.results.bgrep.median_ms).length,tail:cases.filter(w=>w.results.mikasa.p95_ms<w.results.bgrep.p95_ms).length};};
 const stat=stats(selected);
 const rows=run=>run.data.workloads.map(w=>({label:variantTitles[w.id]?.[pt?1:0]??w.id,meta:formatBytes(w.input_bytes,pt)+' · '+Number(w.matches).toLocaleString(pt?'pt-BR':'en-US')+(pt?' linhas':' matches'),results:w.results}));
 const table=run=>renderGrepTable(rows(run),pt,(pt?'Busca esparsa · ':'Sparse scout · ')+run.data.methodology.samples+(pt?' amostras':' samples'),true);
 const repeats=runs.filter(run=>run!==selected).map(run=>{const s=stats(run);return '<details class="cli-bench-method" data-scout-repeat="'+esc(run.file)+'"'+(run.independent?' open':'')+'><summary>'+esc((run.independent?(pt?'Confirmação independente · ':'Independent confirmation · '):(pt?'Rodada histórica · ':'Historical round · '))+run.data.methodology.samples+(pt?' amostras · ':' samples · ')+s.both+'/13 '+(pt?'medianas contra ambos':'medians vs both'))+'</summary><p>'+esc(recordedLabel(run.note,pt))+'</p>'+table(run)+'<p><a href="'+grepVerificationSource+esc(run.file)+'">'+(pt?'Amostras completas':'Full samples')+'</a>.</p></details>';}).join('');
 const primaryBlock=grepOnly||!primary?'':'<div class="table-scroll" tabindex="0" role="region" aria-label="'+(pt?'Quatro operações CLI':'Four CLI workloads')+'"><table class="results"><caption>'+(pt?'SDK atualizado · quatro operações CLI':'Updated SDK · four CLI workloads')+'</caption><thead><tr><th scope="col">'+(pt?'Carga':'Workload')+'</th><th scope="col"><span class="bench-heading">'+benchmarkMark('mikasa')+'Mikasa SDK</span></th><th scope="col"><span class="bench-heading">'+benchmarkMark('blood')+'Blood</span></th><th scope="col">'+(pt?'Ferramenta original':'Original utility')+'</th></tr></thead><tbody>'+primary.workloads.map(w=>{const cells=[w.results.find(r=>r.tool==='mikasa'),w.results.find(r=>['bjq','bgrep','bawk'].includes(r.tool)),w.results.find(r=>['jq','ripgrep','gawk'].includes(r.tool))],min=Math.min(...cells.map(r=>r.median_ms));return '<tr><th scope="row">'+esc(pt?labelsPt[w.id]:w.name)+'</th>'+cells.map((r,i)=>'<td'+(r.median_ms===min?' class="bench-fastest"':'')+'>'+duration(r.median_ms,pt)+(i===2?'<small class="bench-heading">'+benchmarkMark(r.tool)+esc(r.label)+'</small>':'')+'<small>p95 '+duration(r.p95_ms,pt)+'</small><small>'+binarySize(r.binary_size_bytes,pt)+'</small></td>').join('')+'</tr>';}).join('')+'</tbody></table></div><p class="cli-bench-note">'+esc(recordedLabel(build.primary_note,pt))+' <a href="'+grepVerificationSource+esc(build.primary)+'">'+(pt?'Amostras primárias':'Primary samples')+'</a>.</p>';
 const deleg=grepOnly||!delegation?'':'<details class="cli-bench-method"><summary>'+(pt?'Comandos delegados ao mesmo núcleo':'Commands delegated to the same core')+'</summary><div class="table-scroll" tabindex="0" role="region" aria-label="Compiler delegation"><table class="results"><caption>'+(pt?'Latência do compilador':'Compiler latency')+'</caption><thead><tr><th scope="col">'+(pt?'Comando':'Command')+'</th><th scope="col"><span class="bench-heading">'+benchmarkMark('mikasa')+'Mikasa SDK</span></th></tr></thead><tbody>'+delegation.workloads.map(w=>'<tr><th scope="row">'+esc(w.id)+'</th>'+'<td>'+duration(w.results.sdk.median_ms,pt)+'<small>p95 '+duration(w.results.sdk.p95_ms,pt)+'</small></td>'+'</tr>').join('')+'</tbody></table></div></details>';
 return '<section id="frontend-sdk-benchmarks" class="cli-bench-content" data-frontend-sdk-scout><h2>'+(pt?'SDK leve · grep com busca esparsa':'Lightweight SDK · sparse-search grep')+'</h2><p>'+(build.complete_sdk?(pt?'SDK completo recompilado na mesma revisão, com leitura posicional segura. O ranking contém Mikasa e concorrentes externos; a base histórica está nos dados brutos. Medianas, sem promessa de liderança universal: ':'Complete SDK rebuilt from the same revision, using safe positional reads. Only Mikasa and external competitors rank; the historical baseline remains in the raw receipts. Median results, not a universal performance guarantee: '):(pt?'Frontend real atualizado com leitura posicional segura, mantendo o compilador anterior fixado no pacote medido. O ranking contém apenas Mikasa e concorrentes externos; a base histórica está nos dados brutos. Medianas, sem promessa de liderança universal: ':'Real updated frontend using safe positional reads, with the previous compiler pinned in the measured package. Only Mikasa and external competitors rank; the historical baseline remains in the raw receipts. Median results, not a universal performance guarantee: '))+stat.both+'/13 '+(pt?'contra ambos os rivais; ':'against both rivals; ')+stat.blood+'/13 '+(pt?'contra Blood. p95 contra Blood: ':'against Blood. p95 against Blood: ')+stat.tail+'/13.</p><p>'+esc(recordedLabel(selected.note,pt))+'</p>'+table(selected)+repeats+primaryBlock+deleg+'<p class="cli-bench-note"><a href="'+grepVerificationSource+esc(selected.file)+'">'+(pt?'Dados completos selecionados':'Selected full receipt')+'</a> · <a href="'+grepVerificationSource+'grep-scout-build.json">'+(pt?'Procedência de todas as rodadas':'Provenance of all rounds')+'</a>'+(build.complete_sdk?' · <a href="'+grepVerificationSource+'grep-scout-v2-build.json">'+(pt?'Rodadas anteriores':'Earlier rounds')+'</a>':'')+' · <a href="/mikasa/docs/'+(pt?'pt-br/':'')+'frontend-sdk/">'+(pt?'Uso do SDK opcional':'Use the optional SDK')+'</a>.</p></section>';
}

async function loadSdkScout(dir){
 let build;try{build=JSON.parse(await readFile(join(dir,'grep-scout-build.json'),'utf8'));}catch(e){if(e.code==='ENOENT')return null;throw e;}
 const verified=async name=>{if(!/^[a-z0-9_.-]+\.json$/.test(name))throw Error('Invalid scout receipt path');const raw=await readFile(join(dir,name));if(createHash('sha256').update(raw).digest('hex')!==build.receipts?.[name])throw Error('Scout receipt hash mismatch '+name);return JSON.parse(raw.toString('utf8'));};
 const runs=[];for(const run of build.runs){const data=await verified(run.file),manifest=await verified(run.manifest);const ids=new Set(data.workloads.map(w=>w.id));if(data.schema_version!==1||ids.size!==13||data.workloads.length!==13||![...originalVariantIds,...additionalVariantIds].every(id=>ids.has(id))||data.mikasa_revision!==(manifest.frontend_source_revision??manifest.revision)||data.tools.mikasa.binary_sha256!==manifest.files.mikasa||data.tools.baseline_mikasa.binary_sha256!==build.baseline_sha256||manifest.core_sha256!==build.core_sha256)throw Error('Scout revision, binary hash or fixture mismatch');if(build.complete_sdk&&data.methodology?.sdk_frontend?.manifest_sha256!==build.receipts[run.manifest])throw Error('Scout SDK manifest hash mismatch');for(const w of data.workloads){if(!hash.test(w.input_sha256)||!hash.test(w.output_sha256)||w.exit_status!==(w.matches===0?1:0))throw Error('Invalid scout variant');for(const tool of grepTools)checkedTiming(w.results?.[tool],data.methodology.samples);}runs.push({...run,data});}
 const primary=build.primary?validateReceipt(await verified(build.primary)):null,delegation=build.delegation?await verified(build.delegation):null;
 const selected=runs.find(run=>run.file===build.selected);if(!selected)throw Error('Missing selected scout run');
 const manifest=await verified(selected.manifest),candidate=manifest.files.mikasa;
 if(primary&&(primary.mikasa_revision!==(manifest.frontend_source_revision??manifest.revision)||primary.baseline_mikasa_revision!==(build.baseline_revision??manifest.core_source_revision)||primary.workloads.length!==4||primary.workloads.some(w=>w.results.find(r=>r.tool==='mikasa')?.binary_sha256!==candidate||w.baseline_mikasa?.binary_sha256!==build.baseline_sha256)))throw Error('Scout primary binary identity mismatch');
 if(delegation){if(delegation.mikasa_revision!==(manifest.frontend_source_revision??manifest.revision)||delegation.baseline_mikasa_revision!==(manifest.core_source_revision??manifest.revision)||delegation.binary_sha256?.sdk!==candidate||delegation.binary_sha256?.baseline!==build.core_sha256||delegation.sdk?.manifest_sha256!==build.receipts[selected.manifest]||delegation.workloads.length!==6)throw Error('Scout delegation identity mismatch');for(const w of delegation.workloads)for(const tool of ['sdk','baseline'])checkedTiming(w.results?.[tool],delegation.methodology.samples);}
 return {build,runs,primary,delegation};
}
function grepVerificationSummary(verification,pt){
 const {first,second,variants}=verification;
 const value=(result,tool)=>duration(result.results[tool].median_ms,pt);
 const wins=variants.workloads.filter(w=>w.results.mikasa.median_ms<Math.min(w.results.bgrep.median_ms,w.results.ripgrep.median_ms)).length;
 const comparisons=first.results.mikasa.median_ms<first.results.bgrep.median_ms&&second.results.mikasa.median_ms<second.results.bgrep.median_ms?(pt?'O Mikasa superou o Blood nas duas rodadas centrais.':'Mikasa beat Blood in both standard rounds.'):(pt?'Confira a disputa entre os dois nas rodadas centrais.':'Compare both in the standard rounds.');
 return pt?'No arquivo padrão, Mikasa levou '+value(first,'mikasa')+' contra '+value(first,'bgrep')+' do Blood e, na confirmação, '+value(second,'mikasa')+' contra '+value(second,'bgrep')+'. '+comparisons+' Nas '+variants.workloads.length+' variações, Mikasa venceu Blood e ripgrep em '+wins+'.':'On the standard file, Mikasa took '+value(first,'mikasa')+' versus Blood at '+value(first,'bgrep')+' and, in confirmation, '+value(second,'mikasa')+' versus '+value(second,'bgrep')+'. '+comparisons+' Across '+variants.workloads.length+' variations, Mikasa beat Blood and ripgrep in '+wins+'.';
}
export function renderGrepVerification(verification,pt=false){
 const {first,second,variants,samples,files}=verification;
 const paths=files??{confirmation:'grep-adaptive-confirmation.json',variants:'grep-adaptive-variants.json',build:'grep-adaptive-build.json'};
 const repeatRows=[{label:pt?'Teste principal':'Main test',meta:samples[0]+(pt?' amostras':' samples'),results:first.results},{label:pt?'Confirmação independente':'Independent confirmation',meta:samples[1]+(pt?' amostras':' samples'),results:second.results}];
 const variantRows=variants.workloads.map(w=>({label:variantTitles[w.id]?.[pt?1:0]??w.id,meta:formatBytes(w.input_bytes,pt)+' · '+Number(w.matches).toLocaleString(pt?'pt-BR':'en-US')+' '+(pt?'linhas':'matches'),results:w.results}));
 return '<div data-grep-verification class="grep-verification"><h3 id="grep-verification">'+(pt?'Confirmação em outras cargas':'Independent confirmation and workloads')+'</h3><p>'+esc(grepVerificationSummary(verification,pt))+'</p>'+renderGrepTable(repeatRows,pt,pt?'Mesmo arquivo, rodadas independentes · mediana e p95':'Same file, independent rounds · median and p95')+'<p>'+ (pt?'Os executáveis exibidos passaram pela mesma verificação de saída e status de saída em '+variants.workloads.length+' variações adicionais. A carga sem correspondências usa status 1.':'The displayed binaries passed the same byte-level output and exit-status check in '+variants.workloads.length+' additional variations. No-match cases use exit status 1.')+'</p>'+renderGrepTable(variantRows,pt,pt?'Variações de tamanho, densidade e conteúdo · mediana e p95':'Input size, match density and content variations · median and p95')+'<p class="cli-bench-note"><a href="'+grepVerificationSource+paths.confirmation+'">'+samples[1]+(pt?' amostras':'-sample repeat')+'</a> · <a href="'+grepVerificationSource+paths.variants+'">'+variants.workloads.length+(pt?' cenários':' scenarios')+'</a> · <a href="'+grepVerificationSource+paths.build+'">'+(pt?'Proveniência e hashes':'Build provenance and hashes')+'</a></p></div>';
}
async function loadGrepVerification(source,primary){
 const dir=join(source,'..','docs','benchmarks');
 const files=primary.methodology.mikasa_grep_parallelism?.sequential_block_bytes?{build:'grep-hybrid-build.json',confirmation:'grep-confirmation.json',variants:'grep-variants.json'}:{build:'grep-adaptive-build.json',confirmation:'grep-adaptive-confirmation.json',variants:'grep-adaptive-variants.json'};
 let build;try{build=JSON.parse(await readFile(join(dir,files.build),'utf8'));}catch(e){if(e.code==='ENOENT'&&files.build==='grep-adaptive-build.json')return null;throw e;}
 const verified=async name=>{const bytes=await readFile(join(dir,name));if(createHash('sha256').update(bytes).digest('hex')!==build.receipts?.[name])throw Error('Grep receipt hash mismatch '+name);return JSON.parse(bytes.toString('utf8'));};
 await verified('cli-tools.json');const verification=validateGrepVerification(primary,await verified(files.confirmation),await verified(files.variants));
 if(build.source_baseline!==primary.baseline_mikasa_revision||build.source_candidate!==primary.mikasa_revision||build.binary_sha256?.candidate!==verification.first.results.mikasa.binary_sha256||build.binary_sha256?.baseline!==verification.first.results.baseline_mikasa.binary_sha256)throw Error('Grep build provenance mismatch');
 return {...verification,files};
}

const cliLibraryRoutes={'lib-jq':{name:'@jq',ids:['json-project','json-select']},'lib-grep':{name:'@grep',ids:['literal-search']},'lib-awk':{name:'@awk',ids:['awk-fields']}};

// The general dashboard uses the very same library cards as the individual
// guides and keeps older, non-comparable measurements explicitly separated.
export function renderAllLibraryBenchmarks(recorded,pt=false){
 if(!recorded)return '';
 const entries=Object.keys(recorded.libraries).map(key=>{
  const guide=allLibraries.find(g=>g.key===key);if(!guide)throw Error('Missing benchmark guide '+key);
  const title=pt?guide.pt:guide.en;
  return {key,title,html:renderRecordedLibraryBenchmark(recorded,key,pt,{heading:title,anchor:'benchmark-'+key,guideLink:'/mikasa/docs/'+(pt?'pt-br/':'')+guide.key+'/#library-benchmark'})};
 });
 return '<section id="library-benchmarks" class="cli-bench-content" data-benchmark-dashboard-libraries><h2>'+ (pt?'Benchmarks das bibliotecas':'Library benchmarks')+'</h2><p>'+(pt?'Medições publicadas por API, com contexto e unidade próprios. Escolha a biblioteca para ver o código e a metodologia.':'Published API measurements with their own context and units. Open a library for code and methodology.')+'</p><ul class="benchmark-index">'+entries.map(e=>'<li><a href="#benchmark-'+esc(e.key)+'">'+esc(e.title)+'</a></li>').join('')+'</ul>'+entries.map(e=>e.html).join('')+'</section>';
}

function historicalCell(value,unit,pt){
 const range=Array.isArray(value)?value:[value,value];
 if(range.length!==2||range.some(n=>!Number.isFinite(n)||n<=0)||range[0]>range[1])throw Error('Invalid historical benchmark range');
 const fmtv=n=>unit==='ms'?duration(n,pt):unit==='bytes'?formatBytes(n,pt):recordedValue(n,unit,pt)+' '+unit;
 return {range,text:range[0]===range[1]?fmtv(range[0]):fmtv(range[0])+' – '+fmtv(range[1])};
}
export function renderHistoricalToolchain(data,pt=false){
 if(!data)return '';
 if(data.schema_version!==1||!Array.isArray(data.groups))throw Error('Invalid toolchain benchmark data');
 const seen=new Set();
 return '<section id="historical-toolchain" class="cli-bench-content" data-benchmark-dashboard-toolchain><h2>'+(pt?'Histórico de desempenho interno':'Historical implementation performance')+'</h2><p>'+(pt?'Comparações antes/depois documentadas em rodadas anteriores. Não são benchmarks competitivos nem novas medições.':'Documented before/after results from earlier rounds. These are not competitor rankings or new measurements.')+'</p>'+data.groups.map(g=>{
  if(!g.id||seen.has(g.id)||!/^docs\/en\/[a-z0-9_-]+\.md$/i.test(g.source)||!Array.isArray(g.rows)||!g.rows.length)throw Error('Invalid historical benchmark group');seen.add(g.id);
  const label=recordedLabel(g.title,pt);
  for(const row of g.rows){
   if(!['ms','ns','µs','bytes'].includes(row.unit))throw Error('Invalid historical benchmark unit');
   historicalCell(row.before,row.unit,pt);historicalCell(row.after,row.unit,pt);
   if(row.p95)for(const tail of row.p95)historicalCell(tail,row.unit,pt);
  }
  return '<details class="cli-bench-method" data-toolchain-group="'+esc(g.id)+'"><summary>'+esc(label)+'</summary><p>'+esc(recordedLabel(g.note,pt))+'</p><p class="cli-bench-note"><a href="https://github.com/liy77/mikasa/blob/main/'+esc(g.source)+'">'+(pt?'Resultados históricos e reprodução':'Historical results and reproduction')+'</a>.</p></details>';
 }).join('')+'<p class="cli-bench-note"><a href="'+grepVerificationSource+'toolchain-recorded.json">'+(pt?'Dados estruturados':'Structured data')+'</a>.</p></section>';
}

export function renderBenchmarkArchive(files,pt=false){
 if(!files.length)return '';
 const names=files.filter(name=>/^[a-zA-Z0-9_-]+\.(?:json|txt|md)$/.test(name)).sort();
 const groups=[{label:pt?'CLI e experimentos de grep/JSON':'CLI and grep/JSON experiments',match:n=>/^(cli-tools|grep-)/.test(n)}, {label:pt?'Compiladores, AOT e JIT':'Compilers, AOT and JIT',match:n=>/^(native-|jit-)/.test(n)}, {label:pt?'Bibliotecas e ferramentas internas':'Libraries and internal tools',match:()=>true}];
 const remaining=new Set(names);
 return '<section id="benchmark-archive" class="cli-bench-content" data-benchmark-dashboard-archive><h2>'+(pt?'Arquivo de medições e reprodução':'Measurement archive and reproduction')+'</h2><p>'+(pt?'Todas as medições versionadas, inclusive resultados antigos, derrotas, rodadas e experimentos rejeitados. Cada arquivo conserva seus próprios dados e metodologia.':'All versioned measurements, including old results, losses, repeats and rejected experiments. Each file preserves its own data and methodology.')+'</p>'+groups.map(g=>{const list=[...remaining].filter(g.match);list.forEach(n=>remaining.delete(n));return list.length?'<details class="cli-bench-method"><summary>'+esc(g.label)+' ('+list.length+')</summary><ul class="benchmark-archive-list">'+list.map(n=>'<li><a data-benchmark-receipt="'+esc(n)+'" href="'+grepVerificationSource+esc(n)+'">'+esc(n)+'</a></li>').join('')+'</ul></details>':'';}).join('')+'</section>';
}

export function renderProfileExperiments(experiments,pt=false){
 if(!experiments)return '';
 const {primary,variants,jsonRepeat,build}=experiments;
 const standard=validateReceipt(primary),repeat=validateReceipt(jsonRepeat);
 const values=(w,receipt)=>{const a=w.baseline_mikasa,b=w.results.find(r=>r.tool==='mikasa');if(!a||a.output_sha256!==w.expected_output_sha256||a.status!=='ok')throw Error('Missing experimental baseline');return [checkedTiming(a,receipt.methodology.samples),checkedTiming(b,receipt.methodology.samples)];};
 for(const w of standard.workloads)values(w,standard);
 for(const w of repeat.workloads)values(w,repeat);
 for(const w of variants.workloads){checkedTiming(w.results.baseline_mikasa,variants.methodology.samples);checkedTiming(w.results.mikasa,variants.methodology.samples);}
 return '<section id="profile-experiments" class="cli-bench-content" data-benchmark-dashboard-experiments><h2>'+(pt?'Retestes e experimentos':'Repeats and experiments')+'</h2><p>'+(pt?'A projeção JSON foi repetida de forma independente. O Thin LTO foi medido, mas não adotado como padrão: os ganhos foram pequenos e inconsistentes, e o binário aumentou.':'JSON projection was independently repeated. Thin LTO was measured but not adopted as the default: gains were small and inconsistent, and the binary grew.')+'</p><p class="cli-bench-note"><a href="'+grepVerificationSource+'grep-hybrid-json-confirmation.json">'+(pt?'Reteste JSON completo':'Full JSON repeat')+'</a> · <a href="'+grepVerificationSource+'grep-hybrid-experiments.md">'+(pt?'Metodologia e decisão':'Methodology and decision')+'</a> · <a href="'+grepVerificationSource+'grep-hybrid-lto-build.json">'+(pt?'Hashes e amostras':'Hashes and samples')+'</a>.</p></section>';
}

async function loadProfileExperiments(dir){
 let build;try{build=JSON.parse(await readFile(join(dir,'grep-hybrid-lto-build.json'),'utf8'));}catch(e){if(e.code==='ENOENT')return null;throw e;}
 const verified=async name=>{const bytes=await readFile(join(dir,name));if(createHash('sha256').update(bytes).digest('hex')!==build.receipts?.[name])throw Error('Experimental receipt hash mismatch '+name);return JSON.parse(bytes.toString('utf8'));};
 const primary=await verified('grep-hybrid-lto-experiment.json'),variants=await verified('grep-hybrid-lto-variants.json'),jsonRepeat=await verified('grep-hybrid-json-confirmation.json');
 const ids=new Set(variants.workloads.map(w=>w.id));
 if(ids.size!==13||variants.workloads.length!==13||![...originalVariantIds,...additionalVariantIds].every(id=>ids.has(id))||variants.tools?.mikasa?.binary_sha256!==build.binary_sha256?.thin_lto_experiment||variants.tools?.baseline_mikasa?.binary_sha256!==build.binary_sha256?.default_hybrid||primary.workloads.some(w=>w.results.find(r=>r.tool==='mikasa')?.binary_sha256!==build.binary_sha256?.thin_lto_experiment||w.baseline_mikasa?.binary_sha256!==build.binary_sha256?.default_hybrid)||jsonRepeat.workloads.some(w=>w.results.find(r=>r.tool==='mikasa')?.binary_sha256!==build.binary_sha256?.default_hybrid||w.baseline_mikasa?.binary_sha256!==build.binary_sha256?.before))throw Error('Experimental binary identity or fixture mismatch');
 return {build,primary,variants,jsonRepeat};
}
export function renderLibraryBenchmarkSection(guide,data,buffer,recorded,pt=false,verification=null,sdk=null,scout=null,compact=null,standalone=null,paired=null,pairedLatest=null,http=null){
 const route=cliLibraryRoutes[guide.key];let inner,state='measured';
 if(route){inner=renderCliBenchmarks(data,{pt,library:route.name,workloadIds:route.ids});if(guide.key==='lib-grep'&&verification)inner+=renderGrepVerification(verification,pt);if(guide.key==='lib-grep'&&sdk)inner+=scout?renderSdkScoutBenchmark(scout,pt,true)+'<details class="cli-bench-method"><summary>'+(pt?'Histórico: primeira versão do SDK':'History: first SDK version')+'</summary>'+renderSdkBenchmark(sdk,pt,true,true)+'</details>':renderSdkBenchmark(sdk,pt,true);if(guide.key==='lib-grep'&&compact)inner=renderCompactGrep(compact,pt,true)+pairedFullDisclosure(pairedLatest,pt)+historicalGrep(inner.replace('id="library-benchmark"','id="historical-cli-grep"')+renderStandaloneGrep(standalone,pt)+renderPairedGrepDiagnostics(paired,pt),pt);else if(guide.key==='lib-grep')inner+=pairedFullDisclosure(pairedLatest,pt)+renderPairedGrepDiagnostics(paired,pt);}
 else if(http&&['native-http','native-http-classes'].includes(guide.key))inner=renderHttpBenchmark(http,pt).replace('id="http-loopback"','id="library-benchmark"');
 else if(guide.key==='native-buffer'&&buffer)inner=renderBufferBenchmark(buffer,pt).replace('id="buffer-kernel"','id="library-benchmark"');
 else if(recorded?.libraries?.[guide.key])inner=renderRecordedLibraryBenchmark(recorded,guide.key,pt);
 else{
  state='unmeasured';let related='';const prefix='/mikasa/docs/'+(pt?'pt-br/':'');
  if(guide.key==='lib-csv')related='<p><a href="https://github.com/liy77/mikasa/blob/main/scripts/bench_astra_csv.mjs">'+(pt?'Benchmark de CSV reproduzível (400.000 registros, validação byte a byte)':'Reproducible CSV benchmark (400,000 records, byte-level validation)')+'</a>.</p>';
  if(['native-json-documents','lib-json'].includes(guide.key))related='<p><a href="'+prefix+'lib-jq/#library-benchmark">'+(pt?'Medições da ferramenta @jq (não medem a classe Document)':'@jq tool measurements (not the Document class)')+'</a>.</p>';
  if(['native-data','lib-zlib','lib-zlib-bytes'].includes(guide.key))related='<p><a href="'+prefix+'zlib-fast/#library-benchmark">'+(pt?'Medições de codecs de compressão relacionados':'Measurements of related compression codecs')+'</a>.</p>';
  inner='<h2 id="library-benchmark">'+(pt?'Benchmark da biblioteca':'Library benchmark')+'</h2><p class="library-benchmark-empty">'+(pt?'Sem medição comparável publicada para esta API. Não exibimos valores estimados nem medições de outra biblioteca como se fossem desta.':'No comparable measurement published for this API. We do not display estimated values or another library’s timings as its own.')+'</p>'+related+'<a class="text-link" href="'+prefix+'benchmarks/">'+(pt?'Metodologia e benchmarks publicados':'Methodology and published benchmarks')+'</a>';
 }
 return '<section class="library-benchmark-section'+(state==='unmeasured'?' library-benchmark-pending':'')+'" data-library-benchmark="'+esc(guide.key)+'" data-benchmark-state="'+state+'"><span class="library-benchmark-kicker">'+(state==='measured'?(pt?'Medição publicada':'Published measurement'):(pt?'Medição pendente':'Measurement pending'))+'</span>'+inner+(state==='measured'?reproductionLink(pt):'')+'</section>';
}
export async function renderLibraryBenchmarkPages(source,stage,data,buffer,verification=null,sdk=null,scout=null,compact=null,standalone=null,paired=null,pairedLatest=null,http=null){
 let recorded;try{recorded=JSON.parse(await readFile(join(source,'..','docs','benchmarks','library-recorded.json'),'utf8'));}catch(e){if(e.code!=='ENOENT')throw e;}
 for(const guide of allLibraries){for(const pt of [false,true]){
  const p=join(stage,'docs',...(pt?['pt-br']:[]),guide.key,'index.html');let html;try{html=await readFile(p,'utf8');}catch(e){if(e.code==='ENOENT')continue;throw e;}
  const pager=/<nav\b[^>]*class="docs-pager"/;
  if(!pager.test(html))throw Error('Library benchmark insertion point missing: '+guide.key);
  const section=renderLibraryBenchmarkSection(guide,data,buffer,recorded,pt,verification,sdk,scout,compact,standalone,paired,pairedLatest,http);
  html=html.replace(pager,match=>section+match);
  await writeFile(p,html);
 }}
}

// Historical sizes may be joined only by an exact executable SHA-256.
export function verifiedExecutableSizes(receipt){
 if(receipt?.schema_version!==1||!Array.isArray(receipt.executables)||!receipt.executables.length)throw Error('Invalid executable size evidence');
 const sizes=new Map();
 for(const r of receipt.executables){
  if(!r.tool||!r.release||!hash.test(r.binary_sha256??'')||!hash.test(r.source_sha256??'')||!validSize(r.binary_size_bytes)||typeof r.source_url!=='string'||!r.source_url.startsWith('https://')||!r.member)throw Error('Invalid executable size record');
  if(sizes.has(r.binary_sha256)&&sizes.get(r.binary_sha256)!==r.binary_size_bytes)throw Error('Conflicting executable sizes for '+r.binary_sha256);
  sizes.set(r.binary_sha256,r.binary_size_bytes);
 }
 return sizes;
}
export function attachKnownBinarySizes(receipt,index){
 if(!receipt)return;
 const attach=(r,sha=r?.binary_sha256)=>{
  if(!r)return;
  const n=index.get(sha);
  if(validSize(n)&&!validSize(r.binary_size_bytes))r.binary_size_bytes=n;
 };
 for(const w of receipt.workloads??[]){
  if(Array.isArray(w.results))for(const r of w.results)attach(r);
  else for(const [tool,r] of Object.entries(w.results??{})){
   const provenance=receipt.tools?.[tool];
   if(validSize(provenance?.binary_size_bytes))r.binary_size_bytes=provenance.binary_size_bytes;
   attach(r,provenance?.binary_sha256??r.binary_sha256);
  }
  attach(w.baseline_mikasa);
 }
}
// The current compact profile supersedes every old grep view, without
// changing the independently measured JSON/awk cards. Older executable
// profiles remain accessible inside a closed disclosure, never as a second
// active ranking or a page-outline item next to the current result.
export function renderCliBenchmarkDashboard(data,{pt=false,home=false,baseline=null,compact=null,verification=null,sdk=null,scout=null,standalone=null,buffer=null,paired=null,pairedLatest=null}={}){
 const sdkSection=home&&sdk?'<p class="cli-bench-note"><a href="./docs/benchmarks/#frontend-sdk-benchmarks">Lightweight CLI SDK: measured optional deployment</a>.</p>':home?'':scout?renderSdkScoutBenchmark(scout,pt)+'<details class="cli-bench-method"><summary>'+(pt?'Histórico: primeira versão do SDK':'History: first SDK version')+'</summary>'+renderSdkBenchmark(sdk,pt,false,true)+'</details>':renderSdkBenchmark(sdk,pt);
 const oldVerification=verification?(home?'<p class="cli-bench-note grep-confirmation-note">'+esc(grepVerificationSummary(verification,pt))+' <a href="/mikasa/docs/'+(pt?'pt-br/':'')+'lib-grep/#grep-verification">'+(pt?'Ver todas as rodadas':'See all rounds')+'</a>.</p>':renderGrepVerification(verification,pt)):'';
 let content;
 if(compact){
  const current=validateCompactGrep(compact.provenance,compact.rounds),tools=current.rounds[0].tools;
  const currentHome='<section id="compact-grep" class="cli-bench-content" data-current-grep-summary><h2>'+(pt?'Grep compacto — medição atual':'Compact grep — current measurement')+'</h2><p>'+esc(pt?'Menor mediana que Blood e ripgrep em '+compactWins(current.rounds[0])+'/13 e '+compactWins(current.rounds[1])+'/13 nas duas rodadas verificadas.':'Lower median than Blood and ripgrep in '+compactWins(current.rounds[0])+'/13 and '+compactWins(current.rounds[1])+'/13 in the verified rounds.')+'</p><p>'+compactTools.map(tool=>esc((tool==='mikasa'?'Mikasa':tool==='bgrep'?'Blood':'ripgrep')+' · '+binarySize(tools[tool].binary_size_bytes,pt))).join(' · ')+'</p><p><a href="/mikasa/docs/'+(pt?'pt-br/':'')+'lib-grep/#compact-grep">'+(pt?'Ver as 13 cargas atuais e dados completos':'See all 13 current workloads and full results')+'</a></p></section>';
  const nonGrep=renderCliBenchmarks(data,{pt,home,baseline,workloadIds:data.workloads.filter(w=>w.id!=='literal-search').map(w=>w.id)});
  const historical=home?'':historicalGrep(renderCliBenchmarks(data,{pt,library:'@grep',workloadIds:['literal-search']}).replace('id="library-benchmark"','id="historical-cli-grep"')+oldVerification+sdkSection+renderStandaloneGrep(standalone,pt)+renderPairedGrepDiagnostics(paired,pt),pt);
  content=(home?currentHome:renderCompactGrep(compact,pt))+nonGrep+(!home?pairedFullDisclosure(pairedLatest,pt):pairedLatest?'<p class="cli-bench-note"><a href="./docs/benchmarks/#paired-full-profiles">Complete standalone and SDK measurements</a></p>':'')+historical;
 }else{
  content=renderCliBenchmarks(data,{pt,home,baseline})+oldVerification+sdkSection+(!home?renderStandaloneGrep(standalone,pt)+pairedFullDisclosure(pairedLatest,pt)+renderPairedGrepDiagnostics(paired,pt):'');
 }
 return content+(buffer?renderBufferBenchmark(buffer,pt):'')+(home?reproductionLink(pt):'');
}
export async function renderCliBenchmarkPages(source,stage){
 let data;
 try{data=JSON.parse(await readFile(join(source,'..','docs','benchmarks','cli-tools.json'),'utf8'));}
 catch(e){if(e.code==='ENOENT')return;throw e;}
 let baseline;
 try{baseline=JSON.parse(await readFile(join(source,'..','docs','benchmarks','cli-tools-initial.json'),'utf8'));}catch(e){if(e.code!=='ENOENT')throw e;}
 let buffer;
 try{buffer=JSON.parse(await readFile(join(source,'..','docs','benchmarks','native-buffer-allocator.json'),'utf8'));}catch(e){if(e.code!=='ENOENT')throw e;}
 let compiler,compilerReceiptFile=historicalCompilerReceiptFile;
 const compilerDir=join(source,'..','docs','benchmarks');
 try{compiler=validateCompilerReceipt(JSON.parse(await readFile(join(compilerDir,currentCompilerReceiptFile),'utf8')),{requireExecutableSizes:true});compilerReceiptFile=currentCompilerReceiptFile;}catch(e){if(e.code!=='ENOENT')throw e;}
 if(!compiler)try{compiler=validateCompilerReceipt(JSON.parse(await readFile(join(compilerDir,historicalCompilerReceiptFile),'utf8')));}catch(e){if(e.code!=='ENOENT')throw e;}
 const verification=await loadGrepVerification(source,data);
 const dir=join(source,'..','docs','benchmarks');
 const optional=async name=>{try{return JSON.parse(await readFile(join(dir,name),'utf8'));}catch(e){if(e.code==='ENOENT')return null;throw e;}};
 const compact=await loadCompactGrep(dir),paired=await loadPairedGrepDiagnostics(dir),pairedLatest=await loadPairedGrepDiagnostics(dir,latestPairedGrepProvenance);
 const series=await Promise.all(httpReceipts.map(optional));
 const http=series.some(Boolean)?series:null;
 const pilot=await optional('native-size-pilot-2026-12-25.json');
 const recorded=await optional('library-recorded.json'),historical=await optional('toolchain-recorded.json'),standalone=await optional('grep-standalone-6c.json'),experiments=await loadProfileExperiments(dir),sdk=await loadSdkBenchmark(dir),scout=await loadSdkScout(dir);
 if(standalone&&scout?.build.complete_sdk&&(standalone.tools?.mikasa?.binary_sha256!==scout.build.core_sha256||standalone.mikasa_revision!==scout.runs.find(r=>r.file===scout.build.selected)?.data.mikasa_revision))throw Error('Standalone grep does not match the SDK core');
 // Sizes from earlier receipts are usable for another row only when the
 // executable hash is identical. No estimates from a different release.
 const sizes=new Map(),add=(sha,n)=>{
  if(!hash.test(sha??'')||!validSize(n))return;
  if(sizes.has(sha)&&sizes.get(sha)!==n)throw Error('Conflicting executable sizes for '+sha);
  sizes.set(sha,n);
 };
 const exactSizes=await optional('executable-sizes-verified.json');
 if(exactSizes)for(const [sha,n] of verifiedExecutableSizes(exactSizes))add(sha,n);
 const lto=experiments?.build;
 for(const [key,n] of Object.entries(lto?.binary_size_bytes??{}))add(lto.binary_sha256?.[key],n);
 add(sdk?.build.baseline_binary?.sha256,sdk?.build.baseline_binary?.bytes);
 add(sdk?.build.sdk.manifest?.files?.mikasa,sdk?.build.sdk.frontend_bytes);
 add(sdk?.build.sdk.manifest?.core_sha256,sdk?.build.sdk.compiler_core_bytes);
 for(const r of [data,baseline,standalone,verification?.variants,sdk?.primary,sdk?.variants,scout?.primary,...(scout?.runs??[]).map(r=>r.data)])attachKnownBinarySizes(r,sizes);
 if(verification)for(const round of [verification.first,verification.second])for(const r of Object.values(round.results))if(validSize(sizes.get(r.binary_sha256)))r.binary_size_bytes=sizes.get(r.binary_sha256);
 const archive=(await readdir(dir,{withFileTypes:true})).filter(e=>e.isFile()).map(e=>e.name);
 const pages=[['index.html',false,true],['docs/benchmarks/index.html',false,false],['docs/pt-br/benchmarks/index.html',true,false]];
 for(const [name,pt,home] of pages){
  const p=join(stage,name);let html=await readFile(p,'utf8');
  const marker=home?/<div\b[^>]*id="cli-bench-mount"[^>]*>\s*<\/div>/:/<div id="cli-tools"><!-- Native CLI benchmark receipt --><\/div>/;
  if(!marker.test(html))throw Error('Missing benchmark mount '+name);
  const allSections=home?'':renderHttpBenchmark(http,pt)+renderAllLibraryBenchmarks(recorded,pt)+renderProfileExperiments(experiments,pt)+renderHistoricalToolchain(historical,pt)+renderBenchmarkArchive(archive,pt);
  html=html.replace(marker,renderCliBenchmarkDashboard(data,{pt,home,baseline,compact,verification,sdk,scout,standalone,buffer,paired,pairedLatest}));
  // The article outline/navigation must link to the actual results.
  if(home&&compiler){
   html=html.replace(/<figure class="benchmark-figure"[\s\S]*?<\/figure>/,renderCompilerHome(compiler));
   html=html.replace(/Median time to compile a 512-function program into an executable, with arithmetic checks enabled\. Measured on Linux x86-64 with an AMD EPYC 9V45\. This is compile time, not runtime\./,'Median time to compile 512 checked functions into an executable. Four compilers, same Linux x86-64 host and workload. Compilation, not runtime.');
  }
  if(!home){
   if(compiler){
    const checked=/<h2 id="checked">[\s\S]*?(?=<h2 id="jit">)/;
    if(!checked.test(html))throw Error('Missing checked compiler section '+name);
    const past=compilerReceiptFile===currentCompilerReceiptFile?'<details class="cli-bench-method" data-compiler-history><summary>'+(pt?'Histórico: outros hosts e piloto de tamanho (somente referência)':'History: other hosts and size pilot (reference only)')+'</summary><p>'+(pt?'Os dados históricos são independentes; não preenchem tamanhos ou tempos da medição atual.':'Historical receipts are independent; they do not fill sizes or timings of the current run.')+'</p><p><a href="'+grepVerificationSource+historicalCompilerReceiptFile+'">'+(pt?'Tempos anteriores (WSL2)':'Earlier timings (WSL2)')+'</a> · <a href="'+grepVerificationSource+'native-size-pilot-2026-12-25.json">'+(pt?'Piloto de tamanho':'Size pilot')+'</a></p></details>':renderCompilerSizePilot(pilot,pt);
    html=html.replace(checked,renderCompilerReceipt(compiler,pt,compilerReceiptFile)+past);
   }
   html=decorateNativeBenchmarks(html,pt);
   if(allSections){if(!/<h2 id="reproduce">/.test(html))throw Error('Missing benchmark history mount '+name);html=html.replace(/<h2 id="reproduce">/,allSections+'<h2 id="reproduce">');}
   const toc=[...series.flatMap((data,i)=>data?[[['http-loopback','http2-loopback','http3-loopback'][i],['HTTP/1.1','HTTP/2','HTTP/3'][i]]]:[]),['cli-tools',pt?'Ferramentas CLI':'CLI tools'],...(compact?[['compact-grep',pt?'Grep compacto':'Compact grep']]:[]),...(pairedLatest?[['paired-full-profiles',pt?'Convencional e SDK completo':'Standalone and complete SDK']]:[]),...(compact?[['historical-grep-profiles',pt?'Histórico de grep':'Grep history']]:[...(verification?[['grep-verification',pt?'Variações de grep':'Grep workloads']]:[]),...(sdk?[['frontend-sdk-benchmarks',pt?'SDK CLI leve':'Lightweight CLI SDK']]:[]),...(standalone?[['standalone-grep',pt?'Grep convencional':'Standalone grep']]:[])]),...(buffer?[['buffer-kernel','Buffer']]:[]),...(recorded?[['library-benchmarks',pt?'Bibliotecas':'Libraries']]:[]),...(experiments?[['profile-experiments',pt?'Retestes e experimentos':'Repeats and experiments']]:[]),...(historical?[['historical-toolchain',pt?'Desempenho interno':'Internal performance']]:[]),...(archive.length?[['benchmark-archive',pt?'Arquivo':'Archive']]:[])];
   const headings=entries=>entries.map(([id,label])=>'<a href="#'+id+'">'+esc(label)+'</a> ').join('');
   const top=toc.filter(([id])=>['http-loopback','http2-loopback','http3-loopback','cli-tools','compact-grep','grep-verification','frontend-sdk-benchmarks','buffer-kernel'].includes(id)),extra=toc.filter(([id])=>!top.some(t=>t[0]===id));
   html=html.replace(/(<nav class="docs-toc"[^>]*>)/,'$1'+headings(top));
   html=html.replace(/(<nav class="docs-toc"[^>]*>[\s\S]*?)(<a href="#reproduce">)/,'$1'+headings(extra)+'$2');
   if(!compiler)html=html.replace(/(<h2 id="checked">[\s\S]*?<\/h2>)/,'$1<p class="bench-note">'+(pt?'O Blood não aparece nesta tabela histórica sem uma medição de compilação e execução comparável. Os resultados dos utilitários Blood estão nas medições CLI acima.':'Blood is not included in this historical table without comparable compilation and execution timings. The measured Blood CLI results appear above.')+'</p>');
  }
  if(!home)html=html.replace(/<nav\b[^>]*class="docs-pager"/,match=>reproductionLink(pt)+match);
  await writeFile(p,html);
 }
 await renderLibraryBenchmarkPages(source,stage,data,buffer,verification,sdk,scout,compact,standalone,paired,pairedLatest,http);
}
