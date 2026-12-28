import test from 'node:test';
import assert from 'node:assert/strict';
import {renderCliBenchmarks,validateReceipt,decorateNativeBenchmarks,validateCompilerReceipt,renderCompilerReceipt,renderCompilerHome,renderLibraryBenchmarkSection,renderRecordedLibraryBenchmark,validateGrepVerification,renderGrepVerification,renderAllLibraryBenchmarks,renderHistoricalToolchain,renderBenchmarkArchive,renderProfileExperiments,renderSdkBenchmark,renderSdkScoutBenchmark,renderStandaloneGrep,renderBufferBenchmark} from './cli-benchmarks.mjs';
const h='d'.repeat(64);
const receipt={schema_version:1,environment:{platform:'Linux',cpu:'Example CPU'},methodology:{samples:2,warmup:1},workloads:[{id:'json-project',name:'JSON projection',input_bytes:1048576,input_sha256:h,expected_output_sha256:h,results:[{tool:'mikasa',label:'Mikasa',version:'test',status:'ok',median_ms:10,p95_ms:12,samples_ms:[8,12],output_sha256:h,argv:['mikasa','jq']},{tool:'jq',label:'jq',version:'test',status:'ok',median_ms:5,p95_ms:6,samples_ms:[4,6],output_sha256:h},{tool:'bjq',label:'Blood',status:'skipped',reason:'Not installed'}]}]};
test('renders measured losses and skipped rows without inventing timings',()=>{
 const html=renderCliBenchmarks(receipt,{pt:true});
 assert.match(html,/class="cli-bench-row is-mikasa"[^>]*>[\s\S]*?10,00 ms/);assert.match(html,/class="cli-bench-row is-winner"[^>]*>[\s\S]*?mark-jq[\s\S]*?5,00 ms/);assert.match(html,/10,00 ms/);assert.match(html,/5,00 ms/);assert.match(html,/Sem medição/);assert.match(html,/width:50\.000%/);assert.match(html,/Not installed/);
 assert.match(renderCliBenchmarks(receipt,{home:true}),/benchmarks\/#cli-tools/);
});
test('refuses incorrect output hashes even for the fastest result',()=>{
 const bad=structuredClone(receipt);bad.workloads[0].results[0].output_sha256='f'.repeat(64);
 assert.throws(()=>validateReceipt(bad),/Unverified/);
});
test('discloses default grep and AWK worker counts only for measured implementations',()=>{
 const measured=structuredClone(receipt);
 measured.methodology.mikasa_grep_parallelism={max_workers:4};
 measured.methodology.mikasa_awk_parallelism={max_workers:4};
 const html=renderCliBenchmarks(measured);
 assert.match(html,/Grep: ordered large-file pipeline, up to 4 workers/);
 assert.match(html,/AWK: ordered parallel projection with UTF-8 validation, up to 4 workers/);
 assert.doesNotMatch(renderCliBenchmarks(receipt),/ordered large-file pipeline/);
});
test('benchmark cards have one-shot motion targets, marks and no old inline median',()=>{
 const previous=structuredClone(receipt);previous.mikasa_revision='before';
 const measured=structuredClone(receipt);measured.mikasa_revision='new';
 const html=renderCliBenchmarks(measured,{pt:true,baseline:previous});
 assert.match(html,/data-benchmark-motion/);
 assert.match(html,/mark-mikasa/);assert.match(html,/mark-jq/);assert.match(html,/mark-blood/);
 assert.doesNotMatch(html,/Mikasa anterior/);
});
test('native tables decorate only actual columns, never append a blank or duplicate Blood series',()=>{
 const source='<table class="results"><thead><tr><th scope="col">Workload</th><th scope="col">Mikasa</th><th scope="col">Rust</th><th scope="col">C23</th></tr></thead><tbody><tr><th scope="row">Test</th><td>1</td><td>2</td><td>3</td></tr></tbody></table>';
 const out=decorateNativeBenchmarks(source);
 assert.match(out,/mark-mikasa/);assert.match(out,/mark-rust/);assert.match(out,/mark-c/);assert.doesNotMatch(out,/mark-blood|bench-unmeasured|No comparable measurement/);
 assert.equal((out.match(/<td>/g)||[]).length,3);
 const four=source.replace('<th scope="col">C23</th>','<th scope="col">C23</th><th scope="col">Blood</th>').replace('<td>3</td>','<td>3</td><td>4</td>');
 const decorated=decorateNativeBenchmarks(four);
 assert.equal((decorated.match(/mark-blood/g)||[]).length,1);
 assert.equal((decorated.match(/<td>/g)||[]).length,4);
 assert.doesNotMatch(decorated,/bench-unmeasured|No comparable measurement/);
});
test('four compiler tables use one complete raw checked receipt and scale chart honestly',()=>{
 const tools=['mikasa','rust','c','blood'];
 const perTool=fn=>Object.fromEntries(tools.map((tool,index)=>[tool,fn(index)]));
 const sample=perTool(index=>({raw_ns:[(index+1)*1000000,(index+1)*2000000],median_us:(index+1)*1500,p90_us:(index+1)*2000}));
 const checks={recurrence:1766709249,addsub:6340620445103,branch:743708,calls:28712,signed:66813327,links:131068846558,scale:130816};
 const data={samples:2,warmup:1,cpu:'Fixture CPU',platform:'Linux',affinity:[2],versions:perTool(()=>({version:'test',sha256:h})),probes:Object.fromEntries(['add_max','sub_min','mul_max','rem_min','rem_zero'].map(probe=>[probe,perTool(()=>({returncode:1,stderr:'checked failure'}))])),cases:Object.fromEntries(Object.entries(checks).map(([name,checksum])=>[name,{checksum,source_sha256:perTool(()=>h),timings:{compile:sample,...(name==='scale'?{}:{run:sample})}}]))};
 assert.equal(validateCompilerReceipt(data),data);
 const html=renderCompilerReceipt(data,true),home=renderCompilerHome(data);
 assert.match(html,/mark-blood/);assert.match(html,/6,00/);assert.match(html,/1,50/);
 assert.equal((html.match(/<th scope="row">512 funções<\/th>/g)||[]).length,1);
 assert.match(home,/mark-blood/);assert.match(home,/--bench-width:/);
 const bad=structuredClone(data);bad.cases.scale.timings.compile.blood.raw_ns=[1,2];
 assert.throws(()=>validateCompilerReceipt(bad),/aggregate mismatch/);
});

test('library benchmark cards filter the verified receipt instead of borrowing other results',()=>{
 const sample=structuredClone(receipt);const grep=structuredClone(sample.workloads[0]);grep.id='literal-search';grep.name='Literal';grep.results[1].label='ripgrep';grep.results[1].tool='ripgrep';sample.workloads.push(grep);
 const html=renderLibraryBenchmarkSection({key:'lib-jq'},sample,null,null,true);
 assert.match(html,/data-library-benchmark="lib-jq" data-benchmark-state="measured"/);
 assert.match(html,/data-benchmark-workload="json-project"/);assert.doesNotMatch(html,/literal-search/);
 assert.match(html,/library-benchmark/);
 assert.match(renderLibraryBenchmarkSection({key:'native-image'},sample,null,null,true),/data-benchmark-state="unmeasured"/);
});
test('historical documented throughput ranks larger and capacity ranks smaller; no winner for unlike workloads',async()=>{
 const {readFile}=await import('node:fs/promises');const data=JSON.parse(await readFile(new URL('../docs/benchmarks/library-recorded.json',import.meta.url),'utf8'));
 const zlib=renderRecordedLibraryBenchmark(data,'zlib-fast',true);
 assert.match(zlib,/data-benchmark-workload="repeat"[\s\S]*?is-winner[\s\S]*?3\.080,70 MiB\/s/);
 assert.match(zlib,/is-output-winner/);assert.match(zlib,/Maior vazão/);
 const base=renderRecordedLibraryBenchmark(data,'lib-native-base64',false);
 assert.match(base,/is-winner[\s\S]*?GNU coreutils[\s\S]*?11\.40 ms/);
 assert.match(base,/GNU paired WSL2/);assert.match(base,/base64-gnu-inline-2026-12-25\.json/);
 const pairs=JSON.parse(await readFile(new URL('../docs/benchmarks/base64-pairs-2026-12-25.json',import.meta.url),'utf8'));
 for(const phase of ['encode','decode']){
  const card=data.libraries['lib-native-base64'].cards.find(card=>card.id===phase+'-gnu-pairs');
  assert.equal(card.results[0].value,pairs.timings.candidate[phase].median_ms);
  assert.equal(card.results[1].value,pairs.timings.reference[phase].median_ms);
 }
 assert.match(base,/base64-pairs-confirmation-2026-12-25\.json/);
 assert.match(base,/base64-pairs-small-2026-12-25\.json/);
 const bloodReceipt=JSON.parse(await readFile(new URL('../docs/benchmarks/base64-blood-first-2026-12-25.json',import.meta.url),'utf8'));
 for(const phase of ['encode','decode']){
  const card=data.libraries['lib-native-base64'].cards.find(card=>card.id===phase+'-blood');
  for(const result of card.results) assert.equal(result.value,bloodReceipt.operations[phase][result.tool].median_ms);
 }
 const bytesCard=data.libraries['lib-native-base64'].cards.find(card=>card.id==='base64-binary-size-blood');
 assert.deepEqual(bytesCard.results.map(r=>r.value),['mikasa','blood_encode','blood_decode'].map(k=>bloodReceipt.executables[k].bytes));
 assert.match(base,/base64-blood-repeat-2026-12-25\.json/);
 // Latest measurements are visible first; older measurements remain auditable but collapsed.
 for(const pt of [false,true]){
  const html=renderRecordedLibraryBenchmark(data,'lib-native-base64',pt);
  const [current,history]=html.split('<details class="cli-bench-method" data-benchmark-history>');
  assert.ok(history);
  const workloads=part=>Array.from(part.matchAll(/data-benchmark-workload="([^"]+)"/g),m=>m[1]);
  assert.deepEqual(workloads(current),['encode-gnu-pairs','decode-gnu-pairs','encode-blood','decode-blood','base64-binary-size-blood']);
  assert.deepEqual(workloads(history),['encode','decode','encode-paired','decode-paired','encode-gnu-inline','decode-gnu-inline']);
  assert.doesNotMatch(current,pt?/50,24 ms|64,29 ms/:/50\.24 ms|64\.29 ms/);
  assert.match(history,pt?/Histórico de versões anteriores/:/Previous-version history/);
 }

 const fs=renderRecordedLibraryBenchmark(data,'lib-fs',false);
 assert.match(fs,/Bounded read · 101 operations/);assert.match(fs,/Blood/);
 assert.match(fs,/C validates ASCII only/);assert.match(fs,/fs-read-native-2026-12-25\.json/);
 const write=JSON.parse(await readFile(new URL('../docs/benchmarks/fs-write-synced-2026-12-25.json',import.meta.url),'utf8'));
 const writeCard=data.libraries['lib-fs'].cards.find(card=>card.id==='fs-write-synced');
 for(const result of writeCard.results) assert.equal(result.value,write.timings[result.tool].median_ms);
 assert.match(fs,/fs-write-synced-repeat-2026-12-25\.json/);
 assert.doesNotMatch(renderRecordedLibraryBenchmark(data,'native-math',true),/class="cli-bench-row is-winner"/);
});
test('published compiler receipt disambiguates milliseconds and seconds from original raw timings',async()=>{
 const {readFile}=await import('node:fs/promises');const data=JSON.parse(await readFile(new URL('../docs/benchmarks/native-four-2858a6b.json',import.meta.url),'utf8'));
 const html=renderCompilerReceipt(data,false);assert.match(html,/title="2,963\.08 ms">2\.96 s/);assert.match(html,/1 s = 1,000 ms/);
 assert.match(renderCompilerHome(data),/2\.96 s/);assert.match(renderCompilerReceipt(data,true),/2,96 s/);
});

test('adaptive grep disclosure is linked to actual receipt metadata',()=>{
 const measured=structuredClone(receipt); measured.methodology.mikasa_grep_parallelism={max_workers:4,adaptive_min_file_bytes:16777216,adaptive_initial_workers:2,adaptive_widen_output_fraction:0.5};
 assert.match(renderCliBenchmarks(measured),/ordered adaptive pipeline[\s\S]*?starts with 2 workers and widens to 4/);
 assert.doesNotMatch(renderCliBenchmarks(receipt),/ordered adaptive pipeline/);
});

test('grep confirmation and every supplemental case are independently shown, even when Blood wins',async()=>{
 const {readFile}=await import('node:fs/promises');const load=async name=>JSON.parse(await readFile(new URL('../docs/benchmarks/'+name,import.meta.url),'utf8'));
 const primary=await load('cli-tools.json');const hybrid=!!primary.methodology.mikasa_grep_parallelism?.sequential_block_bytes;
 const confirmation=await load(hybrid?'grep-confirmation.json':'grep-adaptive-confirmation.json'),variants=await load(hybrid?'grep-variants.json':'grep-adaptive-variants.json');
 const verified=validateGrepVerification(primary,confirmation,variants);const html=renderGrepVerification(verified,true);
 for(const row of [verified.first,verified.second])for(const tool of ['mikasa','bgrep','ripgrep'])assert.ok(html.includes(row.results[tool].median_ms.toLocaleString('pt-BR',{minimumFractionDigits:2,maximumFractionDigits:2})+' ms'));
 assert.doesNotMatch(html,/Base Mikasa|Mikasa baseline/);
 for(const table of html.matchAll(/<table class="results grep-verification-table">([\s\S]*?)<\/table>/g))for(const row of table[1].matchAll(/<tr><th scope="row">[\s\S]*?<\/tr>/g))assert.equal([...row[0].matchAll(/<td(?:\s[^>]*)?>/g)].length,3);
 assert.match(html,/40 amostras/);assert.match(html,/Sem correspondências/);assert.match(html,/Esparso → denso/);assert.ok(html.includes(variants.workloads.length+' variações'));assert.match(html,/class="bench-fastest"/);
 if(hybrid){assert.match(html,/Arquivo pequeno · esparso/);assert.match(html,/Entrada padrão \(stdin\)/);assert.equal(variants.workloads.length,13);}
 const incomplete=structuredClone(variants);incomplete.workloads.pop();assert.throws(()=>validateGrepVerification(primary,confirmation,incomplete),/Incomplete/);
 const invalid=structuredClone(variants);invalid.workloads[0].results.mikasa.median_ms=1;assert.throws(()=>validateGrepVerification(primary,confirmation,invalid),/aggregates/);
 const bad=structuredClone(confirmation);bad.workloads[0].results[0].binary_sha256='e'.repeat(64);assert.throws(()=>validateGrepVerification(primary,bad,variants),/identity mismatch/);
});

test('the general benchmark dashboard includes every published library, historical group and receipt',async()=>{
 const {readFile,readdir}=await import('node:fs/promises');const dir=new URL('../docs/benchmarks/',import.meta.url);const load=async n=>JSON.parse(await readFile(new URL(n,dir),'utf8'));
 const recorded=await load('library-recorded.json'),historical=await load('toolchain-recorded.json');
 const archiveFiles=(await readdir(dir,{withFileTypes:true})).filter(e=>e.isFile()).map(e=>e.name);
 const experiments={primary:await load('grep-hybrid-lto-experiment.json'),variants:await load('grep-hybrid-lto-variants.json'),jsonRepeat:await load('grep-hybrid-json-confirmation.json'),build:await load('grep-hybrid-lto-build.json')};
 for(const pt of [false,true]){
  const libs=renderAllLibraryBenchmarks(recorded,pt),history=renderHistoricalToolchain(historical,pt),archive=renderBenchmarkArchive(archiveFiles,pt),profile=renderProfileExperiments(experiments,pt);
  assert.equal([...libs.matchAll(/data-recorded-benchmark=/g)].length,Object.keys(recorded.libraries).length);
  for(const [key,lib] of Object.entries(recorded.libraries)){assert.ok(libs.includes('id="benchmark-'+key+'"'));for(const card of lib.cards)assert.ok(libs.includes('data-benchmark-workload="'+card.id+'"'));}
  assert.equal([...history.matchAll(/data-toolchain-group=/g)].length,historical.groups.length);
  assert.doesNotMatch(history,/<table/);
  for(const group of historical.groups)assert.ok(history.includes(group.source));
  assert.equal([...archive.matchAll(/data-benchmark-receipt=/g)].length,archiveFiles.length);
  assert.doesNotMatch(profile,/<table/);
  assert.match(profile,/grep-hybrid-lto-build.json/);
  assert.ok(profile.includes(pt?'não adotado':'not adopted'));
 }
});

test('the SDK is a separate opt-in measurement including compiler costs and all competitor wins',async()=>{
 const {readFile}=await import('node:fs/promises');const dir=new URL('../docs/benchmarks/',import.meta.url);const load=async n=>JSON.parse(await readFile(new URL(n,dir),'utf8'));
 const sdk={primary:await load('cli-tools-frontend-sdk.json'),variants:await load('grep-frontend-sdk-variants.json'),delegation:await load('frontend-sdk-delegation.json'),build:await load('frontend-sdk-build.json')};
 for(const pt of [true,false]){const html=renderSdkBenchmark(sdk,pt);assert.equal([...html.matchAll(/<th scope="row">/g)].length,24);assert.match(html,/Mikasa SDK/);assert.ok(html.includes(pt?'opcional':'opt-in'));assert.ok(html.includes(pt?'Supera Blood em 9':'beats Blood in 9'));for(const mark of ['mikasa','blood','jq','rg','gnu'])assert.ok(html.includes('benchmark-mark mark-'+mark),'missing '+mark);assert.equal([...renderSdkBenchmark(sdk,pt,true).matchAll(/<th scope="row">/g)].length,14);}
});

test('sparse scout shows both complete SDK runs and ranks only external rivals',async()=>{
 const {readFile}=await import('node:fs/promises');const dir=new URL('../docs/benchmarks/',import.meta.url);const load=async n=>JSON.parse(await readFile(new URL(n,dir),'utf8'));
 const build=await load('grep-scout-build.json'),runs=await Promise.all(build.runs.map(async r=>({...r,data:await load(r.file)})));
 const scout={build,runs,primary:await load(build.primary),delegation:await load(build.delegation)};
 for(const pt of [false,true]){
  const html=renderSdkScoutBenchmark(scout,pt);
  assert.equal([...html.matchAll(/<th scope="row">/g)].length,36);
  assert.equal([...renderSdkScoutBenchmark(scout,pt,true).matchAll(/<th scope="row">/g)].length,26);
  assert.ok(html.includes(pt?'13/13 contra ambos os rivais':'13/13 against both rivals'));
  assert.ok(html.includes(pt?'13/13 medianas contra ambos':'13/13 medians vs both'));
  assert.match(html,/data-scout-repeat="grep-sdk-6c-repeat.json" open/);
  assert.doesNotMatch(html,/<th[^>]*>[^<]*(?:Previous SDK|SDK anterior)/);
  const grepTables=[...html.matchAll(/<table class="results grep-verification-table">([\s\S]*?)<\/table>/g)];
  assert.equal(grepTables.length,2);
  for(let n=0;n<runs.length;n++){
   const rows=[...grepTables[n][1].matchAll(/<tr><th scope="row">[\s\S]*?<\/tr>/g)];assert.equal(rows.length,13);
   for(let r=0;r<rows.length;r++){const cells=[...rows[r][0].matchAll(/<td([^>]*)>/g)];assert.equal(cells.length,3);
    const data=runs[n].data.workloads[r].results,values=['mikasa','bgrep','ripgrep'].map(k=>data[k].median_ms),best=Math.min(...values);
    assert.deepEqual(cells.map(c=>c[1].includes('bench-fastest')),values.map(v=>v===best));
   }
  }
  for(const mark of ['mikasa','blood','jq','rg','gnu'])assert.ok(html.includes('mark-'+mark),'missing '+mark);
 }
});

test('standalone grep displays observed losses separately from the SDK',async()=>{
 const {readFile}=await import('node:fs/promises');
 const data=JSON.parse(await readFile(new URL('../docs/benchmarks/grep-standalone-6c.json',import.meta.url),'utf8'));
 const html=renderStandaloneGrep(data,true);
 assert.match(html,/Mikasa lidera Blood em 4\/13/);
 assert.equal([...html.matchAll(/<th scope="row">/g)].length,13);
 assert.doesNotMatch(html,/Mikasa SDK/);
});

test('binary sizes follow measured identity, not version labels, and missing values stay explicit',async()=>{
 const {attachKnownBinarySizes,renderCompilerSizePilot}=await import('./cli-benchmarks.mjs');
 const {readFile}=await import('node:fs/promises');
 const data=structuredClone(receipt);
 data.workloads[0].results[0].binary_sha256=h;
 data.workloads[0].results[1].binary_sha256='e'.repeat(64);
 attachKnownBinarySizes(data,new Map([[h,11279]]));
 const html=renderCliBenchmarks(data,{pt:true});
 assert.match(html,/Binário: 11,01 KiB/);
 assert.match(html,/Binário: não registrado/);
 const read=async name=>JSON.parse(await readFile(new URL('../docs/benchmarks/'+name+'.json',import.meta.url),'utf8'));
 const pilot=await read('native-size-pilot-2026-12-25');
 assert.match(renderCompilerSizePilot(pilot),/Binary: 935 bytes/);
 const decoratedPilot=decorateNativeBenchmarks(renderCompilerSizePilot(pilot));
 assert.equal((decoratedPilot.match(/mark-blood/g)||[]).length,1);
 assert.doesNotMatch(decoratedPilot,/bench-unmeasured/);
 const original=await read('native-four-2858a6b');
 assert.match(renderCompilerReceipt(original),/Binary: not recorded/);
 assert.doesNotMatch(renderCompilerReceipt(original),/Binary: 935 bytes/);
 const libs=await read('library-recorded');
 const base=renderRecordedLibraryBenchmark(libs,'lib-native-base64');
 assert.match(base,/Binary: 11\.01 KiB/);
 assert.match(base,/Binary: 223\.38 KiB/);
 const fs=renderRecordedLibraryBenchmark(libs,'lib-fs');
 assert.match(fs,/Binary: 12\.19 KiB/);
 const library=renderLibraryBenchmarkSection({key:'lib-fs'},receipt,null,libs);
 assert.match(library,/Don’t trust\? Test yourself/);
 const portuguese=renderLibraryBenchmarkSection({key:'lib-fs'},receipt,null,libs,true);
 assert.match(portuguese,/Não confia\? Teste você mesmo/);
 assert.doesNotMatch(portuguese,/Don’t trust\? Test yourself/);
 assert.match(library,/github\.com\/liy77\/mikasa\/tree\/main\/scripts\/benchmarks/);
});

test('file size units scale automatically and localize decimals',async()=>{
 const {formatBytes}=await import('./cli-benchmarks.mjs');
 assert.equal(formatBytes(935),'935 bytes');
 assert.equal(formatBytes(1024),'1.00 KiB');
 assert.equal(formatBytes(12690,true),'12,39 KiB');
 assert.equal(formatBytes(4504568,true),'4,30 MiB');
 assert.equal(formatBytes(1073741824),'1.00 GiB');
 assert.equal(formatBytes(1048575),'1.00 MiB');
});

test('current FS read results match both complete receipts and retain earlier measurements',async()=>{
 const {readFile}=await import('node:fs/promises');
 const read=async name=>JSON.parse(await readFile(new URL('../docs/benchmarks/'+name+'.json',import.meta.url),'utf8'));
 const data=await read('library-recorded');
 const cards=data.libraries['lib-fs'].cards;
 for(const phase of ['first','repeat']){
  const raw=await read('fs-read-blocking-'+phase+'-2026-12-25');
  const card=cards.find(c=>c.id==='fs-read-blocking-'+phase);
  assert.equal(raw.samples,60);
  assert.match(raw.process_wait,/blocking pipe drain/);
  assert.equal(card.historical,undefined);
  for(const [index,result] of card.results.entries()){
   const tool=index===4?'baseline':result.tool;
   assert.equal(result.value,raw.timings[tool].median_ms);
   assert.equal(result.p95,raw.timings[tool].p95_ms);
   assert.equal(result.binary_size_bytes,raw.executables[tool].size);
  }
  assert.ok(card.results.slice(1).every(r=>card.results[0].value<r.value));
 }
 const controls=await read('fs-read-polling-controls-2026-12-25');
 assert.equal(controls.rounds.length,4);
 assert.ok(cards.find(c=>c.id==='fs-read-confirmation').historical);
 const html=renderRecordedLibraryBenchmark(data,'lib-fs',true);
 const [current,history]=html.split('<details class="cli-bench-method" data-benchmark-history>');
 assert.match(current,/Leitura limitada · repetição \(Linux\)/);
 assert.doesNotMatch(current,/Mikasa · anterior|Mikasa · baseline/);
 assert.match(current,/Binário: 12,47 KiB/);
 assert.match(history,/3,11 ms/);
});

test('latest atomic replacement cards use verified overlay receipts, preserving ext4 history',async()=>{
 const {readFile}=await import('node:fs/promises');
 const read=async name=>JSON.parse(await readFile(new URL('../docs/benchmarks/'+name+'.json',import.meta.url),'utf8'));
 const data=await read('library-recorded');
 const cards=data.libraries['lib-fs'].cards;
 for(const phase of ['first','repeat']){
  const raw=await read('fs-write-osync-'+phase+'-2026-12-25');
  const card=cards.find(c=>c.id==='fs-write-osync-'+phase);
  assert.equal(raw.payload_bytes,54);
  assert.equal(raw.samples,60);
  assert.equal(raw.filesystem_type,'overlay');
  assert.equal(raw.mikasa_sync_mode,'osync-small');
  assert.match(raw.process_wait,/blocking pipe drain/);
  assert.equal(card.historical,undefined);
  for(const [index,result] of card.results.entries()){
   const tool=index===4?'baseline':result.tool;
   assert.equal(result.value,raw.timings[tool].median_ms);
   assert.equal(result.p95,raw.timings[tool].p95_ms);
   assert.equal(result.binary_size_bytes,raw.executables[tool].size);
  }
  assert.ok(card.results.slice(1).every(r=>card.results[0].value<r.value));
 }
 assert.ok(cards.find(c=>c.id==='fs-write-synced-repeat').historical);
 const html=renderRecordedLibraryBenchmark(data,'lib-fs',true);
 const [current,history]=html.split('<details class="cli-bench-method" data-benchmark-history>');
 assert.match(current,/Substituição sincronizada · repetição \(Linux overlay\)/);
 assert.match(current,/Binário: 12,34 KiB/);
 assert.match(history,/22,075 ms|22,08 ms/);
});

test('previous revisions remain raw reference data, never ranked against Mikasa',async()=>{
 const {readFile}=await import('node:fs/promises');
 const load=async name=>JSON.parse(await readFile(new URL('../docs/benchmarks/'+name+'.json',import.meta.url),'utf8'));
 const data=await load('library-recorded');
 const previous=data.libraries['lib-fs'].cards.find(c=>c.id==='fs-read-blocking-first').results.find(r=>r.reference_only);
 assert.equal(previous.label.pt,'Mikasa · anterior');
 for(const pt of [false,true]){
  for(const [key,lib] of Object.entries(data.libraries)){
   const html=renderRecordedLibraryBenchmark(data,key,pt);
   assert.doesNotMatch(html,/<span class="bench-tool-name">Mikasa · (?:anterior|baseline|e36c9e2)<\/span>/);
   for(const card of lib.cards){
    const figure=html.match(new RegExp('data-benchmark-workload="'+card.id+'"[\\s\\S]*?<\\/figure>'))?.[0];
    assert.ok(figure,card.id);
    assert.equal([...figure.matchAll(/<li class="cli-bench-row/g)].length,card.results.filter(r=>!r.reference_only).length);
   }
  }
  const sample={schema_version:1,libraries:{x:{source:'docs/en/sample.md',note:'test',cards:[{id:'rank',title:'Test',unit:'ms',better:'lower',results:[{tool:'mikasa',label:'Mikasa',value:2},{tool:'c',label:'C',value:3},{tool:'mikasa',label:'Mikasa old',value:1,reference_only:true}]}]}}};
  const html=renderRecordedLibraryBenchmark(sample,'x',pt);
  assert.match(html,/class="cli-bench-row is-winner"[\s\S]*?mark-mikasa/);
  assert.doesNotMatch(html,/Mikasa old/);
  const buffer=renderBufferBenchmark(await load('native-buffer-allocator'),pt);
  assert.equal([...buffer.matchAll(/<li class="cli-bench-row/g)].length,2);
  assert.doesNotMatch(buffer,/class="cli-bench-winner"/);
 }
});

test('recovered executable sizes match the historical competitors by exact hash',async()=>{
 const {attachKnownBinarySizes,verifiedExecutableSizes}=await import('./cli-benchmarks.mjs');
 const {readFile}=await import('node:fs/promises');
 const read=async name=>JSON.parse(await readFile(new URL('../docs/benchmarks/'+name+'.json',import.meta.url),'utf8'));
 const evidence=await read('executable-sizes-verified');
 const sizes=verifiedExecutableSizes(evidence);
 assert.equal(sizes.size,6);
 const historical=await read('cli-tools');
 attachKnownBinarySizes(historical,sizes);
 for(const w of historical.workloads)for(const r of w.results){
  if(r.tool!=='mikasa'&&r.status==='ok')assert.equal(r.binary_size_bytes,sizes.get(r.binary_sha256));
 }
 const variant=await read('grep-variants');
 attachKnownBinarySizes(variant,sizes);
 for(const w of variant.workloads){
  assert.equal(w.results.bgrep.binary_size_bytes,4451248);
  assert.equal(w.results.ripgrep.binary_size_bytes,5445512);
 }
 const invalid=structuredClone(evidence);
 invalid.executables.push({...evidence.executables[0],binary_size_bytes:123});
 assert.throws(()=>verifiedExecutableSizes(invalid),/Conflicting executable sizes/);
 const bad=structuredClone(evidence);bad.executables[0].binary_sha256='not-a-hash';
 assert.throws(()=>verifiedExecutableSizes(bad),/Invalid executable size record/);
});

test('compact grep shows selected static CRT, both complete winning rounds, and all binary sizes',async()=>{
 const {validateCompactGrep,renderCompactGrep}=await import('./cli-benchmarks.mjs');
 const {readFile}=await import('node:fs/promises');
 const read=async name=>JSON.parse(await readFile(new URL('../docs/benchmarks/'+name,import.meta.url),'utf8'));
 const provenance=await read('grep-compact-optimization-round3-provenance-2026-12-25.json');
 const rounds=await Promise.all(provenance.selected.map(read));
 const validated=validateCompactGrep(provenance,rounds);
 const html=renderCompactGrep(validated,true);
 const series=Array.from(html.matchAll(/data-median="([^"]+)" data-p95="([^"]+)"/g),m=>[Number(m[1]),Number(m[2])]);
 assert.deepEqual(series,rounds.flatMap(r=>r.workloads.flatMap(w=>['mikasa','bgrep','ripgrep'].map(key=>{
   const {median_ms,p95_ms}=w.results[key];
   return [median_ms,p95_ms];
 }))));
 assert.match(html,/13\/13 na primeira rodada e 13\/13 na segunda/);
 assert.match(html,/CRT estática/);
 assert.match(html,/Linux x86-64 \(tmpfs\)/);
 assert.match(html,/6,16 ms e 6,21 ms/);
 assert.match(html,/não uma garantia geral/);
 assert.equal((html.match(/<th scope="row">/g)||[]).length,26);
 for(const size of ['3,96 MiB','4,25 MiB','5,19 MiB'])assert.ok(html.includes('Binário: '+size),size);
 assert.doesNotMatch(html,/Mikasa anterior|not recorded|não registrado|3,05 MiB|0,006 ms/);
 assert.match(html,/Não é o SDK inteiro/);
 const altered=structuredClone(rounds);
 altered[1].tools.bgrep.binary_size_bytes++;
 assert.throws(()=>validateCompactGrep(provenance,altered),/rival identity mismatch/);
 const priorProvenance=await read('grep-compact-optimization-round2-provenance-2026-12-25.json');
 const prior=validateCompactGrep(priorProvenance,await Promise.all(priorProvenance.selected.map(read)));
 const oldProvenance=await read('grep-compact-provenance-2026-12-25.json');
 const historical=validateCompactGrep(oldProvenance,await Promise.all(oldProvenance.selected.map(read)));
 const withHistory=renderCompactGrep({...validated,history:[prior,historical]},true);
 assert.match(withHistory,/<details class="cli-bench-method"><summary>CRT estática: somente referência histórica<\/summary>/);
 assert.match(withHistory,/<details class="cli-bench-method"><summary>Frontend dinâmico: somente referência histórica<\/summary>/);
 assert.match(withHistory,/id="compact-grep-legacy-static"/);
 assert.match(withHistory,/id="compact-grep-legacy"/);
 assert.equal((withHistory.match(/id="compact-grep"/g)||[]).length,1);
 assert.match(withHistory,/11\/13 na primeira rodada e 12\/13 na segunda/);
 assert.match(withHistory,/0,006 ms menor/);
 assert.match(withHistory,/6\/13 na primeira rodada e 8\/13 na segunda/);
 assert.match(withHistory,/Linux x86-64 \(overlayfs\)/);
 assert.match(withHistory,/Binário: 3,05 MiB/);
});

test('generated dashboard and grep guide expose only current grep by default; old profiles are closed references',async t=>{
 const {mkdtemp,mkdir,writeFile,readFile,rm}=await import('node:fs/promises');
 const {tmpdir}=await import('node:os');
 const {join,dirname}=await import('node:path');
 const {fileURLToPath}=await import('node:url');
 const {renderCliBenchmarkPages}=await import('./cli-benchmarks.mjs');
 const stage=await mkdtemp(join(tmpdir(),'mikasa-grep-visibility-'));
 t.after(()=>rm(stage,{recursive:true,force:true}));
 const doc='<nav class="docs-toc"><a href="#reproduce">Reproduce</a></nav><h2 id="checked">Checked</h2><h2 id="jit">JIT</h2><div id="cli-tools"><!-- Native CLI benchmark receipt --></div><h2 id="reproduce">Reproduce</h2><nav class="docs-pager"></nav>';
 for(const [name,html] of [
  ['index.html','<div id="cli-bench-mount"></div>'],
  ['docs/benchmarks/index.html',doc],
  ['docs/pt-br/benchmarks/index.html',doc],
  ['docs/lib-grep/index.html','<nav class="docs-pager"></nav>'],
  ['docs/pt-br/lib-grep/index.html','<nav class="docs-pager"></nav>'],
 ]){
  const path=join(stage,name);await mkdir(dirname(path),{recursive:true});await writeFile(path,html);
 }
 await renderCliBenchmarkPages(fileURLToPath(new URL('.',import.meta.url)),stage);
 // Model initial HTML visibility, including nested disclosures. A closed
 // parent hides all of its descendants, even an independently open child.
 const visible=html=>{
  let out='',at=0;const stack=[];
  const shown=()=>!stack.includes(false);
  for(const match of html.matchAll(/<details\b[^>]*>|<\/details>/gi)){
   if(shown())out+=html.slice(at,match.index);
   if(match[0].startsWith('</'))stack.pop();
   else stack.push(/\sopen(?:\s|=|>)/i.test(match[0]));
   at=match.index+match[0].length;
  }
  if(shown())out+=html.slice(at);
  return out;
 };
 for(const name of ['docs/benchmarks/index.html','docs/pt-br/benchmarks/index.html','docs/lib-grep/index.html','docs/pt-br/lib-grep/index.html']){
  const html=await readFile(join(stage,name),'utf8'),active=visible(html);
  assert.match(active,/id="compact-grep"/,name);
  assert.match(active,/13\/13[^<]+13\/13/,name);
  assert.doesNotMatch(active,/id="standalone-grep"|id="frontend-sdk-benchmarks"|id="grep-verification"|data-benchmark-workload="literal-search"|id="compact-grep-legacy(?:-static)?"/,name);
  assert.doesNotMatch(active,/Mikasa anterior|Mikasa · anterior/,name);
  assert.match(html,/<details id="historical-grep-profiles" class="cli-bench-method" data-grep-history>/,name);
  assert.match(html,/id="standalone-grep"/,name);
  assert.match(html,/grep-standalone-6c\.json/,name);
  assert.match(html,/id="frontend-sdk-benchmarks"/,name);
  assert.match(html,/data-benchmark-workload="literal-search"/,name);
  assert.doesNotMatch(active,/href="#standalone-grep"|href="#frontend-sdk-benchmarks"|href="#grep-verification"/,name);
  const compact=active.match(/<section id="compact-grep"[\s\S]*?<\/section>/)?.[0]??'';
  for(const size of name.includes('pt-br')?['3,96 MiB','4,25 MiB','5,19 MiB']:['3.96 MiB','4.25 MiB','5.19 MiB'])assert.ok(compact.includes(size),name+' '+size);
  assert.doesNotMatch(compact,/not recorded|não registrado/,name);
  if(name.includes('/benchmarks/')){
   const checked=active.match(/<h2 id="checked">[\s\S]*?(?=<h2 id="jit">)/)?.[0]??'';
   assert.match(checked,/native-four-sized-3681fc9-2026-12-25\.json/,name);
   assert.doesNotMatch(checked,/not recorded|não registrado|bench-unmeasured|data-compiler-size-pilot/,name);
   assert.equal((checked.match(/mark-blood/g)||[]).length,2,name);
   assert.match(html,/<details class="cli-bench-method" data-compiler-history>/,name);
   assert.match(html,/native-size-pilot-2026-12-25\.json/,name);
  }
 }
 const home=await readFile(join(stage,'index.html'),'utf8');
 assert.match(home,/data-current-grep-summary/);
 assert.match(home,/13\/13[^<]+13\/13/);
 for(const size of ['3.96 MiB','4.25 MiB','5.19 MiB'])assert.ok(home.includes(size),size);
 assert.doesNotMatch(home,/data-benchmark-workload="literal-search"|Grep in the standalone executable|grep-verification|frontend-sdk-benchmarks/);
 assert.match(home,/data-benchmark-workload="json-project"/);
 assert.match(home,/data-benchmark-workload="awk-fields"/);
});

test('paired diagnostic validates exact profiles and never ranks the SDK against ordinary Mikasa',async()=>{
 const {readFile}=await import('node:fs/promises');
 const {validatePairedGrepDiagnostics,renderPairedGrepDiagnostics}=await import('./cli-benchmarks.mjs');
 const read=async name=>JSON.parse(await readFile(new URL('../docs/benchmarks/'+name,import.meta.url),'utf8'));
 const provenance=await read('grep-paired-49662dc-provenance.json'),manifest=await read(provenance.build.sdk_manifest),runs=await Promise.all(provenance.runs.map(async r=>({...r,data:await read(r.file),entry:await read(r.startup)})));
 const paired=validatePairedGrepDiagnostics(provenance,manifest,runs);
 for(const pt of [false,true]){const html=renderPairedGrepDiagnostics(paired,pt);assert.match(html,/data-paired-grep/);assert.ok(html.includes(pt?'convencional 4/13 contra Blood':'standalone 4/13 vs Blood'));assert.ok(html.includes(pt?'SDK 12/13 contra Blood':'SDK 12/13 vs Blood'));assert.equal([...html.matchAll(/data-paired-profile=/g)].length,7);
  const tables=[...html.matchAll(/<table class="results grep-verification-table">([\s\S]*?)<\/table>/g)];assert.equal(tables.length,7);
  for(const t of tables){const rows=[...t[1].matchAll(/<tr><th scope="row">[\s\S]*?<\/tr>/g)];assert.equal(rows.length,13);for(const row of rows)assert.equal([...row[0].matchAll(/<td(?:>| )/g)].length,3)}
 }
 const invalid=structuredClone(runs);invalid[0].data.tools.baseline_mikasa.binary_sha256='e'.repeat(64);assert.throws(()=>validatePairedGrepDiagnostics(provenance,manifest,invalid),/Invalid paired grep receipt/);
 const wrong=structuredClone(runs);wrong[0].data.workloads[0].results.mikasa.median_ms=0.001;assert.throws(()=>validatePairedGrepDiagnostics(provenance,manifest,wrong),/aggregates/);
});

test('latest full ordinary and installed SDK pair remains distinct from compact-only results',async()=>{
 const {readFile}=await import('node:fs/promises'),{validatePairedGrepDiagnostics,renderPairedGrepDiagnostics}=await import('./cli-benchmarks.mjs');
 const read=async name=>JSON.parse(await readFile(new URL('../docs/benchmarks/'+name,import.meta.url),'utf8'));
 const filename='grep-paired-73a72e6-provenance.json',provenance=await read(filename),manifest=await read(provenance.build.sdk_manifest),runs=await Promise.all(provenance.runs.map(async r=>({...r,data:await read(r.file),entry:await read(r.startup)})));
 const paired={...validatePairedGrepDiagnostics(provenance,manifest,runs),filename,current:true};
 for(const pt of [false,true]){const html=renderPairedGrepDiagnostics(paired,pt);assert.match(html,/id="paired-grep-current"/);assert.doesNotMatch(html,/id="paired-grep-experiment"/);assert.ok(html.includes(pt?'convencional 4/13 contra Blood':'standalone 4/13 vs Blood'));assert.ok(html.includes(pt?'SDK 12/13 contra Blood':'SDK 12/13 vs Blood'));assert.equal([...html.matchAll(/data-paired-profile=/g)].length,2);assert.ok(html.includes(filename));}
});

test('current checked compiler timings and sizes use exactly the same verified binaries',async()=>{
 const {readFile}=await import('node:fs/promises');
 const {formatBytes}=await import('./cli-benchmarks.mjs');
 const current=JSON.parse(await readFile(new URL('../docs/benchmarks/native-four-sized-3681fc9-2026-12-25.json',import.meta.url),'utf8'));
 assert.equal(validateCompilerReceipt(current,{requireExecutableSizes:true}),current);
 assert.equal(Object.keys(current.cases).length,7);
 for(const pt of [false,true]){
  const html=renderCompilerReceipt(current,pt);
  const tables=[...html.matchAll(/<table class="results four-compiler-table">([\s\S]*?)<\/table>/g)];
  assert.equal(tables.length,2);
  assert.equal((tables[0][1].match(/<th scope="row">/g)||[]).length,7);
  assert.equal((tables[1][1].match(/<th scope="row">/g)||[]).length,6);
  for(const table of tables){
   assert.equal((table[1].match(/mark-blood/g)||[]).length,1);
   for(const row of table[1].matchAll(/<tr><th scope="row">[\s\S]*?<\/tr>/g)){
    assert.equal((row[0].match(/<td(?:\s|>)/g)||[]).length,4);
    assert.equal((row[0].match(pt?/Binário: /g:/Binary: /g)||[]).length,4);
   }
  }
  assert.doesNotMatch(html,/not recorded|não registrado|bench-unmeasured/);
  assert.match(html,/native-four-sized-3681fc9-2026-12-25\.json/);
  for(const c of Object.values(current.cases))for(const tool of ['mikasa','rust','c','blood']){
   const size=c.executable_size_bytes[tool].samples;
   assert.ok(html.includes(formatBytes(Math.min(...size),pt)),tool);
  }
 }
 const home=renderCompilerHome(current);assert.doesNotMatch(home,/Binary: not recorded/);
 const invalid=structuredClone(current);invalid.cases.links.executable_size_bytes.blood.samples.pop();
 assert.throws(()=>validateCompilerReceipt(invalid),/Missing measured executable size or hash/);
 const invalidHash=structuredClone(current);invalidHash.cases.recurrence.executable_size_bytes.rust.sample_sha256[0]='not a sha';
 assert.throws(()=>validateCompilerReceipt(invalidHash),/Missing measured executable size or hash/);
 const invalidOutput=structuredClone(current);invalidOutput.cases.signed.output_verification.stdout_sha256=h;
 assert.throws(()=>validateCompilerReceipt(invalidOutput),/Missing exact compiler output verification/);
});
