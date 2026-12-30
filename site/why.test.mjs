import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {formatBytes} from './cli-benchmarks.mjs';

const read=path=>readFileSync(new URL(path,import.meta.url),'utf8');
const receipt=name=>JSON.parse(read('../docs/benchmarks/'+name));
const CLI='cli-tools-standalone-2026-12-30.json',HTTP2='http2-2026-12-30.json';
const SDK='native-sdk-size-2026-12-30.json',COVERAGE='native-aot-coverage-2026-12-30.json';
const median=values=>{const s=[...values].sort((a,b)=>a-b);return s[(s.length-1)/2];};

for(const pt of [false,true]){
  const html=read(pt?'./docs/pt-br/why/index.html':'./docs/why/index.html');
  const n=(v,d=2)=>v.toLocaleString(pt?'pt-BR':'en-US',{minimumFractionDigits:d,maximumFractionDigits:d});
  const charts=html.match(/<figure class="pq-chart">[\s\S]*?<\/figure>/g);
  const bars=chart=>[...chart.matchAll(/class="pq-value">([^<]+)<\/span>\s*<span class="pq-size">[^:]+: ([^<]+)</g)].map(m=>m[1]+'|'+m[2]).sort();
  const limits=html.slice(html.indexOf('id="pq-limits"'));

  test((pt?'pt-br':'en')+' why page charts only current receipts',()=>{
    const linked=[...html.matchAll(/docs\/benchmarks\/([\w.-]+\.json)/g)].map(m=>m[1]);
    for(const name of [CLI,HTTP2,SDK])assert.ok(linked.includes(name),name);
    for(const name of new Set(linked))assert.ok(!receipt(name).reference_only,name+' is reference only');
  });

  test((pt?'pt-br':'en')+' why page matches the tool, HTTP/2, size and coverage receipts',()=>{
    const cli=receipt(CLI);
    const shown=charts.filter(c=>c.includes(CLI));
    assert.equal(shown.length,3);
    ['json-project','awk-fields','literal-search'].forEach((id,i)=>{
      const rows=cli.workloads.find(w=>w.id===id).results;
      assert.deepEqual(bars(shown[i]),rows.map(r=>n(r.median_ms)+' ms|'+formatBytes(r.binary_size_bytes,pt)).sort());
      for(const r of rows)assert.ok(shown[i].includes(r.binary_sha256),r.tool);
    });

    const http=receipt(HTTP2),c=http.cases['64'],chart=charts.find(c=>c.includes(HTTP2));
    const clients=['Mikasa Native AOT','Mikasa Astra VM','C libcurl','Mikasa Precise'];
    assert.deepEqual(bars(chart),clients.map(k=>n(c.median_ns[k]/1000)+' µs|'+formatBytes(http.executables[k].bytes,pt)).sort());
    for(const k of clients)assert.ok(chart.includes(http.executables[k].sha256),k);
    const cpu=k=>median(c.runs[k].map(r=>r.process_cpu_ns));
    assert.ok(limits.includes(n(cpu('Mikasa Native AOT')/cpu('C libcurl'),1)+'×'));
    assert.ok(limits.includes(n(c.median_ns['Mikasa Precise']/1000,0)+' µs'));

    const sdk=receipt(SDK);
    for(const features of ['default','none']){
      const b=sdk.builds.find(b=>b.tool==='mikasa'&&b.profile==='strip'&&b.features===features);
      assert.ok(limits.includes(formatBytes(b.bytes,pt)),features);
    }
    const cov=receipt(COVERAGE);
    assert.match(limits,new RegExp(cov.ok+'\\D{1,12}'+cov.total));
  });
}
