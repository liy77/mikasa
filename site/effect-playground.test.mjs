import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile,writeFile,mkdir,mkdtemp,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {renderEffectPlayground} from './effect-playground.mjs';
import {readOutcome,readRetry,readDeadline,exampleCode} from './assets/effect-playground.js';

const bytes=await readFile(new URL('./assets/effect-playground.wasm',import.meta.url));
const {instance,module}=await WebAssembly.instantiate(bytes);
const e=instance.exports;
test('real effect WASM is self-contained; every outcome matches shared library semantics',()=>{
 assert.deepEqual(WebAssembly.Module.imports(module),[]);
 const status={mode:2,status:7,value:10,nextStatus:0,nextValue:42};
 assert.deepEqual(readOutcome(e,status),{status:0,value:42,cleanupStatus:0,ok:true});
 assert.deepEqual(readOutcome(e,{...status,mode:1}),{status:7,value:0,cleanupStatus:0,ok:false});
 assert.deepEqual(readOutcome(e,{...status,mode:1,status:0,nextStatus:9}),{status:9,value:0,cleanupStatus:0,ok:false});
 assert.deepEqual(readOutcome(e,{...status,status:0}),{status:0,value:10,cleanupStatus:0,ok:true});
 assert.deepEqual(readOutcome(e,{...status,mode:5,status:0}),{status:-1,value:0,cleanupStatus:0,ok:false});
 const cleaned={mode:3,status:0,value:42,cleanup:-5,cleanupAgain:-6,nextValue:99};
 assert.deepEqual(readOutcome(e,cleaned,true),{status:0,value:42,cleanupStatus:-5,ok:false});
 assert.deepEqual(readOutcome(e,{...cleaned,cleanup:0},true),{status:0,value:42,cleanupStatus:-6,ok:false});
 assert.deepEqual(readOutcome(e,{...cleaned,status:7,cleanup:0,cleanupAgain:0},true),{status:0,value:99,cleanupStatus:0,ok:true});
 assert.deepEqual(readOutcome(e,{...cleaned,mode:4,status:7,cleanup:0,cleanupAgain:0},true),{status:7,value:0,cleanupStatus:0,ok:false});
});
test('actual bounded retry policy and no fake scheduling',()=>{
 const state={attempts:5,initial:100,maximum:250,status:7,cleanup:0};
 const rows=readRetry(e,state);
 assert.equal(rows.valid,true);
 assert.deepEqual(rows.rows.map(x=>x.delay),[100,200,250,250,-1]);
 assert.deepEqual(rows.rows.map(x=>x.retry),[true,true,true,true,false]);
 assert.ok(readRetry(e,{...state,status:0}).rows.every(x=>!x.retry));
 assert.ok(readRetry(e,{...state,cleanup:-5}).rows.every(x=>!x.retry));
 for(const invalid of [{attempts:0},{attempts:65},{initial:-1},{maximum:99},{maximum:60001}]){
  const actual=readRetry(e,{...state,...invalid});
  assert.deepEqual(actual,{valid:false,rows:[{attempt:1,retry:false,delay:-1}]});
 }
 const high=readRetry(e,{...state,attempts:64,initial:50000,maximum:60000});
 assert.equal(high.rows.length,64);
 assert.equal(high.rows[62].delay,60000);
 assert.equal(high.rows[63].delay,-1);
});
test('shared deadline arithmetic consumes a supplied monotonic clock, not a fake timer',()=>{
 assert.deepEqual(readDeadline(e,1000,500,1000),{valid:true,remaining:500,expired:false});
 assert.deepEqual(readDeadline(e,1000,500,1250),{valid:true,remaining:250,expired:false});
 assert.deepEqual(readDeadline(e,1000,500,2000),{valid:true,remaining:0,expired:true});
 assert.deepEqual(readDeadline(e,1000,0,1000),{valid:true,remaining:0,expired:true});
 assert.deepEqual(readDeadline(e,1000,-1,1000),{valid:false,remaining:-1,expired:false});
 assert.deepEqual(readDeadline(e,1000,60001,1000),{valid:false,remaining:-1,expired:false});
 assert.equal(e.deadline(9223372036854775807n,1n,0n,0),0n);
});
test('generated snippets use public API and reflect selected controls',()=>{
 assert.match(exampleCode('outcome',{mode:2,status:7,value:10,nextStatus:0,nextValue:42}),/first\.recover\(next\)/);
 assert.match(exampleCode('cleanup',{mode:3,status:0,value:42,cleanup:-5,cleanupAgain:-6,nextValue:99}),/closed\.withCleanup\(-6\)/);
 assert.match(exampleCode('retry',{attempts:4,initial:100,maximum:250,status:7,cleanup:0}),/RetryPolicy::exponential\(4, 100, 250\)/);
 assert.match(exampleCode('deadline',{duration:500}),/Deadline::after\(500\)/);
});
test('both locales expose the accessible lab and local assets',async()=>{
 const dir=await mkdtemp(join(tmpdir(),'effect-lab-pages-'));
 try{
  await mkdir(join(dir,'assets'),{recursive:true});
  await writeFile(join(dir,'assets','effect-playground.wasm'),bytes);
  for(const lang of ['','pt-br']){
   const path=join(dir,'docs',lang,'native-effect');await mkdir(path,{recursive:true});await writeFile(join(path,'index.html'),'<html><head></head><body><h1>Effect</h1><p>Docs</p></body></html>');
  }
  await renderEffectPlayground(dir);
  for(const lang of ['','pt-br']){
   const html=await readFile(join(dir,'docs',lang,'native-effect','index.html'),'utf8');
   assert.match(html,lang?/Laboratório Effect/:/Effect lab/);
   assert.equal((html.match(/role="tab"/g)||[]).length,4);
   assert.match(html,/effect-playground\.js/);
   assert.match(html,/effect-playground\.css/);
   assert.match(html,/data-effect-output/);
   assert.match(html,/data-effect-sound/);
   assert.match(html,/WebAssembly/);
  }
  assert.ok((await readFile(join(dir,'assets','effect-playground-highlight.js'))).length>1000);
 }finally{await rm(dir,{recursive:true,force:true})}
});

test('vendored nonmusical UI feedback is WAV with explicit CC0 provenance',async()=>{
 for(const file of ['effect-click.wav','effect-run.wav','effect-success.wav','effect-failure.wav']){const wave=await readFile(new URL('./assets/'+file,import.meta.url));assert.equal(wave.subarray(0,4).toString(),'RIFF');assert.equal(wave.subarray(8,12).toString(),'WAVE');}
 const license=await readFile(new URL('./assets/effect-sounds-LICENSE.txt',import.meta.url),'utf8');assert.match(license,/Creative Commons Zero/);assert.match(license,/4596a49eaf5a533948d49a47467f606bcdea70ff/);
});
