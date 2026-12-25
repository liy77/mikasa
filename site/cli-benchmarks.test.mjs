import test from 'node:test';
import assert from 'node:assert/strict';
import {renderCliBenchmarks,validateReceipt,decorateNativeBenchmarks} from './cli-benchmarks.mjs';
const h='d'.repeat(64);
const receipt={schema_version:1,environment:{platform:'Linux',cpu:'Example CPU'},methodology:{samples:2,warmup:1},workloads:[{id:'json-project',name:'JSON projection',input_bytes:1048576,input_sha256:h,expected_output_sha256:h,results:[{tool:'mikasa',label:'Mikasa',version:'test',status:'ok',median_ms:10,p95_ms:12,samples_ms:[8,12],output_sha256:h,argv:['mikasa','jq']},{tool:'jq',label:'jq',version:'test',status:'ok',median_ms:5,p95_ms:6,samples_ms:[4,6],output_sha256:h},{tool:'bjq',label:'Blood',status:'skipped',reason:'Not installed'}]}]};
test('renders measured losses and skipped rows without inventing timings',()=>{
 const html=renderCliBenchmarks(receipt,{pt:true});
 assert.match(html,/10,00 ms/);assert.match(html,/5,00 ms/);assert.match(html,/Sem medição/);assert.match(html,/width:50\.000%/);assert.match(html,/Not installed/);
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
test('native table uses tool marks and an explicit unmeasured Blood cell',()=>{
 const source='<table class="results"><thead><tr><th scope="col">Workload</th><th scope="col">Mikasa</th><th scope="col">Rust</th><th scope="col">C23</th></tr></thead><tbody><tr><th scope="row">Test</th><td>1</td><td>2</td><td>3</td></tr></tbody></table>';
 const out=decorateNativeBenchmarks(source);
 assert.match(out,/mark-mikasa/);assert.match(out,/mark-rust/);assert.match(out,/mark-c/);assert.match(out,/mark-blood/);
 assert.match(out,/No comparable measurement/);
 assert.equal((out.match(/class="bench-unmeasured"/g)||[]).length,1);
});
