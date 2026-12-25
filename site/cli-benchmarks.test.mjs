import test from 'node:test';
import assert from 'node:assert/strict';
import {renderCliBenchmarks,validateReceipt} from './cli-benchmarks.mjs';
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
