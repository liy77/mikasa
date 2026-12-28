import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile,writeFile,mkdir,mkdtemp,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {renderEffectPlayground} from './effect-playground.mjs';
import {readExample,readOutcome,readPurePlan,readPurePair,readRetryAt,readRetry,readDeadline,runBrowserPlan,resultKind,cueFor,cueAssetName,exampleCode,exampleCatalog,exampleLibrary,resolveExample,searchExamples} from './assets/effect-playground.js';

import {lessonsFor} from './effect-lessons.mjs';
import * as runtime from './assets/effect-runtime.js';

test('one bilingual picker covers every method, native task and Fx recipe',()=>{
 for(const pt of [true,false]){
  const items=exampleLibrary(runtime,pt);
  assert.deepEqual(items.map(item=>item.mode).filter(id=>id!=null).sort(),exampleCatalog().map(item=>item.mode).sort());
  assert.ok(items.every(item=>item.group && !item.group.includes('undefined')));
  for(const [tab,catalog] of [['rt',runtime.catalog],['fx',runtime.typedCatalog]]){
   for(const sample of catalog){
    const item=resolveExample(items,tab+'.'+sample.id);
    assert.equal(item.sample,sample);
    assert.equal(item.title,pt?sample.pt:sample.en);
    if(tab==='rt')assert.equal(resolveExample(items,'ts.'+sample.id),item);
   }
  }
  assert.equal(resolveExample(items,'raceAll').mode,54);
  assert.equal(resolveExample(items,'map').mode,27);
  assert.equal(resolveExample(items,'Effect::map').mode,80);
  assert.equal(resolveExample(items,'unknown').mode,18);
 }
});

test('each search result has a short explanation and a single category in both languages',()=>{
 for(const pt of [true,false]){
  const library=exampleLibrary(runtime,pt);
  const groups=new Set(library.map(row=>row.group));
  assert.equal(groups.size,23);
  assert.equal(library.length,233);
  assert.equal(new Set(library.map(row=>row.tab+'.'+(row.mode??row.sample.id))).size,library.length);
  for(const item of library){
   assert.ok(item.description.length>8 && item.description.length<=80,item.name);
   assert.notEqual(item.name,item.description);
   if(item.sample)assert.ok(runtime.program(item.sample,4).includes(item.name),item.name);
  }
  const heap=pt?'Heap e memória':'Heap & memory';
  const vector=pt?'vetor':'vector';
  assert.equal(searchExamples(library,'',heap).length,9);
  assert.deepEqual(searchExamples(library,vector,heap).map(item=>item.sample.id),['boxed_vector']);
  assert.equal(searchExamples(library,'race',heap).length,0);
  assert.ok(searchExamples(library,pt?'primeiro sucesso':'first success').some(row=>row.mode===49));
  assert.ok(searchExamples(library,pt?'concorrencia':'concurrency').some(row=>row.mode===18));
  assert.equal(searchExamples(library,'and_then')[0].mode,1);
  for(const query of ['map','catch','race','fx.boxed_vector','rt.values','retry','timeout']){
    const matches=searchExamples(library,query);
    const sections=matches.map(x=>x.group).filter((v,i,a)=>i===0||a[i-1]!==v);
    assert.equal(new Set(sections).size,sections.length,query);
  }
 }
});

test('every lesson explains the mechanism and a use case in both languages',()=>{
 for(const pt of [true,false]){
  const catalog=exampleLibrary(runtime,pt),lessons=lessonsFor(pt);
  assert.equal(Object.keys(lessons).length,catalog.length);
  for(const item of catalog){
   const key=item.sample?item.tab+'.'+item.sample.id:item.mode;
   const [how,when]=lessons[key];
   assert.ok(how.length>40 && when.length>20,item.name);
   assert.notEqual(how,item.description);
   assert.notEqual(how,lessonsFor(!pt)[key][0]);
  }
 }
});

const bytes=await readFile(new URL('./assets/effect-playground.wasm',import.meta.url));
const {instance,module}=await WebAssembly.instantiate(bytes);
const e=instance.exports;
const result=(status,value,cleanup_status=0,defect=0)=>({status,value,cleanup_status,defect,ok:status===0&&cleanup_status===0&&defect===0,is_failure:status!==0&&defect===0,is_defect:defect!==0});
test('real effect WASM is self-contained; every outcome matches shared library semantics',()=>{
 assert.deepEqual(WebAssembly.Module.imports(module),[]);
 const status={mode:2,status:7,value:10,nextStatus:0,nextValue:42};
 assert.deepEqual(readOutcome(e,status),result(0,42,0));
 assert.deepEqual(readOutcome(e,{...status,mode:1}),result(7,0,0));
 assert.deepEqual(readOutcome(e,{...status,mode:1,status:0,nextStatus:9}),result(9,0,0));
 assert.deepEqual(readOutcome(e,{...status,status:0}),result(0,10,0));
 assert.deepEqual(readOutcome(e,{...status,mode:5,status:0}),result(-1,0,0));
 const cleaned={mode:3,status:0,value:42,cleanup:-5,cleanupAgain:-6,nextValue:99};
 assert.deepEqual(readOutcome(e,cleaned,true),result(0,42,-5));
 assert.deepEqual(readOutcome(e,{...cleaned,cleanup:0},true),result(0,42,-6));
 assert.deepEqual(readOutcome(e,{...cleaned,status:7,cleanup:0,cleanupAgain:0},true),result(0,99,0));
 assert.deepEqual(readOutcome(e,{...cleaned,mode:4,status:7,cleanup:0,cleanupAgain:0},true),result(7,0,0));
});
test('all expanded constructors, defects, compositions and checked transforms use shared WASM',()=>{
 const input={status:7,value:10,nextStatus:0,nextValue:42,sourceKind:0,mapOperation:0};
 assert.deepEqual(readOutcome(e,{...input,mode:6}),result(0,10));
 assert.deepEqual(readOutcome(e,{...input,mode:7}),result(7,0,0,7));
 assert.deepEqual(readOutcome(e,{...input,mode:7,status:0}),result(-1,0,0,-1));
 for(const mode of [2,10,28]){
  assert.deepEqual(readOutcome(e,{...input,mode}),result(0,42));
  assert.deepEqual(readOutcome(e,{...input,mode,sourceKind:1}),result(7,0,0,7));
 }
 assert.deepEqual(readOutcome(e,{...input,mode:8,status:0}),result(0,42));
 assert.deepEqual(readOutcome(e,{...input,mode:9,status:0}),result(0,10));
 assert.deepEqual(readOutcome(e,{...input,mode:9,status:0,nextStatus:3}),result(3,0));
 assert.deepEqual(readOutcome(e,{...input,mode:11,status:0}),result(0,42));
 assert.deepEqual(readOutcome(e,{...input,mode:12,status:0}),result(0,52));
 assert.deepEqual(readOutcome(e,{...input,mode:13,status:0}),result(0,420));
 assert.deepEqual(readOutcome(e,{...input,mode:27,status:0,mapOperation:3,nextValue:0}),result(-2,0));
 assert.deepEqual(readOutcome(e,{...input,mode:27,status:0,mapOperation:1,nextValue:4}),result(0,6));
 assert.deepEqual(readOutcome(e,{...input,mode:19}),result(7,0));
 assert.deepEqual(readOutcome(e,{...input,mode:20,sourceKind:1}),result(7,0,0,7));
 assert.deepEqual(readOutcome(e,{...input,mode:24}),result(0,10));
 assert.deepEqual(readOutcome(e,{...input,mode:25}),result(7,0));
 assert.deepEqual(readOutcome(e,{...input,mode:26}),result(7,0,0,7));
 assert.equal(e.outcome(12,0n,9223372036854775807n,0n,1n,0n,0n,0n,0n,0),-1n);
});
test('real lazy scalar plan and ordered pure pair; failure stops plan execution',()=>{
 const state={operation:0,left:21,right:2,operation2:2,left2:6,right2:7};
 assert.deepEqual(readPurePlan(e,state),result(0,23));
 assert.deepEqual(readPurePlan(e,{...state,mode:29,operation:3,right:0}),result(-2,0));
 assert.deepEqual(readPurePlan(e,{...state,operation:99}),result(-3,0,0,-3));
 assert.deepEqual(readPurePlan(e,{...state,operation:4,left:1,right:10001}),result(-11,0));
 assert.deepEqual(readPurePair(e,state),{status:0,defect:0,cleanup_status:0,first:23,second:42,count:2,ok:true});
 assert.deepEqual(readPurePair(e,{...state,operation2:3,right2:0}),{status:-2,defect:0,cleanup_status:0,first:23,second:0,count:1,ok:false});
 assert.deepEqual(readPurePair(e,{...state,operation:3,right:0}),{status:-2,defect:0,cleanup_status:0,first:0,second:0,count:0,ok:false});
});
test('live browser host timers and Promise settlement produce real shared WASM outcomes',async()=>{
 const state={mode:16,duration:25,timeout:100,status:0,value:42};
 const slept=await runBrowserPlan(e,state);assert.deepEqual(slept.result,result(0,0));assert.ok(slept.elapsedMs>=25);
 const timed=await runBrowserPlan(e,{...state,mode:21,duration:250,timeout:15});assert.deepEqual(timed.result,result(-8,0));assert.ok(timed.elapsedMs>=15);assert.equal(timed.reason,'timeout');
 assert.deepEqual((await runBrowserPlan(e,{...state,duration:-1})).result,result(-3,0));
 assert.deepEqual((await runBrowserPlan(e,{...state,mode:21,timeout:-1})).result,result(-3,0));
 assert.deepEqual((await runBrowserPlan(e,{...state,mode:17,timeout:0})).result,result(0,42));
 assert.deepEqual((await runBrowserPlan(e,{...state,mode:17,status:-7})).result,result(-7,0,0,-7));
 assert.deepEqual((await runBrowserPlan(e,{...state,mode:30,status:-7})).result,result(-7,0));
 assert.deepEqual((await runBrowserPlan(e,{...state,mode:30,timeout:60001})).result,result(-3,0));
 const controller=new AbortController(),pending=runBrowserPlan(e,{...state,duration:400},controller.signal);
 setTimeout(()=>controller.abort(),10);await assert.rejects(pending,{name:'AbortError'});
 const already=new AbortController();already.abort();await assert.rejects(runBrowserPlan(e,state,already.signal),{name:'AbortError'});
});
test('real result states distinguish fatal from ordinary failure and observed timeout',()=>{
 assert.equal(resultKind(result(0,42)),'success');
 assert.equal(resultKind(result(-8,0)),'failure');
 assert.equal(resultKind(result(-8,0),'timeout'),'timeout');
 assert.equal(resultKind(result(-8,0,0,-8),'timeout'),'fatal');
 assert.equal(resultKind(result(0,42,-5)),'cleanup');
 assert.equal(resultKind(result(7,0,0,7)),'fatal');
 const state={mode:32,status:0,value:10,nextStatus:0,nextValue:42,sourceKind:0,cleanup:-5};
 assert.deepEqual(readOutcome(e,state),result(0,10,-5));
 assert.deepEqual(readOutcome(e,{...state,sourceKind:1,status:7}),result(7,0,-5,7));
 assert.deepEqual(readOutcome(e,{...state,mode:33}),result(0,10));
});
test('every public @effect method has a real selectable example',async()=>{
 const source=await readFile(new URL('../std/native_effect.mika',import.meta.url),'utf8');
 const labels=new Set(exampleCatalog().map(item=>item.title)),missing=[];
 let className='',count=0;
 const titleFor=(cls,method)=>{
   if(cls==='Effect')return 'Effect::'+method;
   if(cls==='EffectResult')return method==='ok'?'EffectResult.ok':method;
   if(cls==='EffectPlan')return 'plan.'+method;
   if(cls==='EffectPair')return 'EffectPair.'+method;
   if(cls==='EffectList')return method==='create'?'EffectList::create':'list.'+method;
   if(cls==='EffectBatch')return method==='ok'?'EffectBatch.ok':'batch.'+method;
   if(cls==='RetryPolicy')return ['exponential','fixed','immediate'].includes(method)?'RetryPolicy::'+method:'policy.'+method;
   if(cls==='Deadline')return method==='after'?'Deadline::after':'deadline.'+method;
   return '';
 };
 for(const line of source.split(/\r?\n/)){
   const found=/^class (\w+)/.exec(line);if(found){className=found[1];continue;}
   const method=/^ {4}(?:static )?\w+ (\w+)\(/.exec(line);
   if(!method)continue;
   const name=titleFor(className,method[1]);if(!name)continue;
   count++;if(!labels.has(name))missing.push(className+'.'+method[1]);
 }
 assert.equal(count,126);assert.deepEqual(missing,[]);
 for(const example of exampleCatalog()){
   const code=exampleCode(example.tab,example.state);
   const method=example.mode===55?"all":example.mode===72?"retry":example.title.split(/::|\./).at(-1);
   assert.ok(code.includes(method+'('),example.title+' must actually call its method');
 }
});
test('retry constructors are selectable and executable',()=>{
 const catalog=exampleCatalog();
 for(const name of ['plan.retry_within','RetryPolicy::fixed','RetryPolicy::immediate']){
  const entry=catalog.find(item=>item.title===name);
  assert.ok(entry,name);assert.equal(entry.engine,name==='plan.retry_within'?'browser':'wasm',name);
  assert.equal(entry.tab,'outcome');
  const code=exampleCode(entry.tab,{...entry.state,attempts:3,initial:20,maximum:60,timeout:200});
  assert.ok(code.includes(name.split(/::|\./).at(-1)+'('),code);
  assert.match(code,/println\(/);
 }
 assert.match(exampleCode('outcome',{mode:37,attempts:3,initial:20,maximum:60,timeout:200}),/plan\.retry_within\(policy, 200\)/);
 assert.match(exampleCode('outcome',{mode:38,attempts:3,initial:20}),/RetryPolicy::fixed\(3, 20\)/);
 assert.match(exampleCode('outcome',{mode:39,attempts:3}),/RetryPolicy::immediate\(3\)/);
});
test('actual bounded retry policy and no fake scheduling',()=>{
 const state={attempts:5,initial:100,maximum:250,status:7,cleanup:0};
 const rows=readRetry(e,state);
 assert.equal(rows.valid,true);
 assert.deepEqual(rows.rows.map(x=>x.delay),[100,200,250,250,-1]);
 assert.deepEqual(rows.rows.map(x=>x.retry),[true,true,true,true,false]);
 assert.ok(readRetry(e,{...state,status:0}).rows.every(x=>!x.retry));
 assert.ok(readRetry(e,{...state,cleanup:-5}).rows.every(x=>!x.retry));
 assert.ok(readRetry(e,{...state,sourceKind:1}).rows.every(x=>!x.retry));
 assert.deepEqual(readRetryAt(e,state,2),{attempt:2,retry:true,delay:200});
 assert.deepEqual(readRetryAt(e,state,99),{attempt:99,retry:false,delay:-1});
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
 assert.match(exampleCode('cleanup',{mode:3,status:0,value:42,cleanup:-5,cleanupAgain:-6,nextValue:99}),/closed\.with_cleanup\(-6\)/);
 assert.match(exampleCode('retry',{attempts:4,initial:100,maximum:250,status:7,cleanup:0}),/RetryPolicy::exponential\(4, 100, 250\)/);
 assert.match(exampleCode('deadline',{duration:500}),/Deadline::after\(500\)/);
 assert.match(exampleCode('outcome',{mode:7,status:9}),/Effect::die\(9\)/);
 assert.match(exampleCode('outcome',{mode:14,operation:3,left:42,right:2}),/Effect::sync\(3, 42, 2\)/);
 assert.match(exampleCode('outcome',{mode:16,duration:500}),/Effect::sleep\(500\)/);
 assert.match(exampleCode('outcome',{mode:17,status:-7,value:0,timeout:20}),/promise.reject\(-7\)/);
 assert.match(exampleCode('outcome',{mode:30,status:-7,value:0,timeout:20}),/Effect::try_promise/);
 assert.match(exampleCode('outcome',{mode:18,operation:0,left:1,right:2,operation2:2,left2:3,right2:4}),/Effect::all\(list\)/);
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
   assert.doesNotMatch(html,/role="tab"|data-effect-shortcuts/);
   assert.match(html,/aria-labelledby="effect-method"/);
   assert.match(html,/effect-playground\.js/);
   assert.match(html,/effect-playground\.css/);
   assert.match(html,/data-effect-output/);
   assert.match(html,/data-effect-sound/);
   assert.match(html,/data-effect-cancel/);
   assert.match(html,/WebAssembly/);
   assert.match(html,lang?/Todos os exemplos rodam aqui/:/Every example runs here/);
  }
  assert.ok((await readFile(join(dir,'assets','effect-playground-highlight.js'))).length>1000);
 }finally{await rm(dir,{recursive:true,force:true})}
});

test('vendored nonmusical UI feedback is WAV with explicit CC0 provenance',async()=>{
 for(const file of ['effect-click.wav','effect-run.wav','effect-success.wav','effect-failure.wav','effect-fatal.wav']){const wave=await readFile(new URL('./assets/'+file,import.meta.url));assert.equal(wave.subarray(0,4).toString(),'RIFF');assert.equal(wave.subarray(8,12).toString(),'WAVE');}
 const license=await readFile(new URL('./assets/effect-sounds-LICENSE.txt',import.meta.url),'utf8');assert.match(license,/Kit Langton/);assert.match(license,/MIT License/);assert.match(license,/CC0 1.0 Universal/);assert.match(license,/9950fe66f993a6660dab9c2651dcbcd899ffd83b/);
});

test('deadline expiration uses the warning cue, not the success chime',()=>{
 assert.equal(cueFor('expired'),'failure');
 assert.equal(cueFor('timeout'),'failure');
 assert.equal(cueFor('success'),'success');
 assert.equal(cueFor('fatal'),'fatal');
});

test('primary UI transients are bounded PCM, with explicit CC0 fallback routes',async()=>{
 for(const kind of ['click','run','success','failure','fatal']){
  assert.equal(cueAssetName(kind),'./effect-ui-'+kind+'.wav');
  assert.equal(cueAssetName(kind,true),'./effect-'+kind+'.wav');
  const bytes=await readFile(new URL('./assets/'+cueAssetName(kind),import.meta.url));
  assert.equal(bytes.subarray(0,4).toString(),'RIFF');
  assert.equal(bytes.readUInt16LE(22),1);
  assert.equal(bytes.readUInt32LE(24),24000);
  assert.equal(bytes.readUInt16LE(34),16);
  assert.ok(bytes.length>2000&&bytes.length<=48044);
  let peak=0;
  for(let i=44;i<bytes.length;i+=2)peak=Math.max(peak,Math.abs(bytes.readInt16LE(i)));
  assert.ok(peak>1000&&peak<9000);
  assert.equal(bytes.readInt16LE(44),0);
  assert.equal(bytes.readInt16LE(bytes.length-2),0);
 }
});

test('all browser examples execute with the real WASM adapter',async()=>{
  const catalog=exampleCatalog();
  assert.equal(catalog.length,130);
  for(const {tab,state,engine,title} of catalog){
    assert.ok(['wasm','browser'].includes(engine),title);
    if(tab!=='outcome')continue;
    const data=engine==='browser'?(await runBrowserPlan(e,{...state,duration:1})).result:readExample(e,state);
    assert.equal(typeof data.ok,'boolean',title);
    assert.ok(Number.isSafeInteger(data.status),title);
  }
});
test('shared list and batch handles close even for partial results',()=>{
  const run=(mode,patch={})=>readExample(e,{...exampleCatalog().find(x=>x.mode===mode).state,...patch});
  for(let i=0;i<100;i++){
    assert.deepEqual(run(18).values,[27,12,21,16]);
    assert.deepEqual(run(18,{failAt:1}).values,[27]);
    assert.equal(run(18,{failAt:0}).status,-7);
  }
  assert.equal(run(40).info.count,0);
  assert.equal(run(41).info['valid() →'],false);
  assert.equal(run(42).info['count() →'],2);
  assert.equal(run(43).info.count,2);
  assert.equal(run(44,{index:1}).value,42);
  assert.equal(run(44,{index:-1}).defect,-3);
  assert.equal(run(45).info.valid,false);
  assert.deepEqual(run(46,{operation2:3,right2:0}).values,[23]);
  assert.equal(run(47,{index:2}).status,-3);
  assert.equal(run(47,{index:1}).value,42);
  assert.equal(run(48).info['value_at(0).status'],-2);
  assert.equal(run(48,{operation:3,right:0}).info['value_at(0).status'],-3);
  assert.equal(run(23,{operation:3,right:0,cleanup:-7}).status,-2);
  assert.equal(run(23,{operation:3,right:0,cleanup:-7}).cleanup_status,-7);
  assert.deepEqual(run(38).delays,[20,20,-1]);
  assert.deepEqual(run(39).delays,[0,0,-1]);
  assert.equal(run(38,{initial:-1}).ok,false);
});
test('real retry attempts respect backoff, cancellation and the shared deadline',async()=>{
  const s={...exampleCatalog().find(x=>x.mode===22).state,operation:3,right:0,initial:6};
  const data=await runBrowserPlan(e,s);
  assert.equal(data.result.status,-2);
  assert.deepEqual(data.result.history.map(x=>x.delay),[6,12,0]);
  assert.ok(data.elapsedMs>=18);
  assert.equal((await runBrowserPlan(e,{...s,right:1})).result.history.length,1);
  assert.equal((await runBrowserPlan(e,{...s,attempts:0})).result.status,-3);
  for(const timeout of [0,5,6]){
    const timed=await runBrowserPlan(e,{...s,mode:37,timeout});
    assert.equal(timed.reason,'timeout');assert.equal(timed.result.status,-8);
    assert.equal(timed.result.history.length,timeout?1:0);
  }
  const cancel=new AbortController();
  const pending=runBrowserPlan(e,{...s,initial:100},cancel.signal);
  cancel.abort();await assert.rejects(pending,{name:'AbortError'});
});

test('a pending Promise reaches the real timeout without a producer',async()=>{
  const state={mode:17,pending:true,timeout:15,status:0,value:42};
  const data=await runBrowserPlan(e,state);
  assert.equal(data.reason,'timeout');assert.equal(data.result.status,-8);
  assert.ok(data.elapsedMs>=15);
  assert.doesNotMatch(exampleCode('outcome',state),/promise\.(resolve|reject)/);
});

test('concurrency limits control admission, preserve order and stop on the first failure',async()=>{
 const state=exampleCatalog().find(e=>e.mode===18).state;
 await Promise.all([1,2,3,0].map(async concurrency=>{
   let active=0,peak=0;
   const {result}=await runBrowserPlan(e,{...state,concurrency},new AbortController().signal,step=>{
     active+=step.phase==='running'?1:-1;peak=Math.max(peak,active);
   });
   assert.equal(peak,concurrency||4);assert.equal(active,0);
   assert.deepEqual(result.values,[27,12,21,16]);assert.equal(result.ok,true);
 }));
 const {result}=await runBrowserPlan(e,{...state,concurrency:2,failAt:1});
 assert.equal(result.status,-7);
 assert.deepEqual(result.states,['interrupted','failure','skipped','skipped']);
 const payment=await runBrowserPlan(e,{...state,mode:55,paymentFail:1});
 assert.deepEqual(payment.result.states,['success','failure','skipped']);
});
test('first success wins, losers are interrupted, and failures do not win',async()=>{
 const state=exampleCatalog().find(e=>e.mode===54).state;
 const [normal,recovered,failed,pair]=await Promise.all([state,{...state,raceCase:1},{...state,raceCase:2},{...state,mode:49}].map(s=>runBrowserPlan(e,s)));
 assert.deepEqual(normal.result.states,['interrupted','interrupted','interrupted','success']);
 assert.equal(normal.result.winner,3);assert.equal(normal.result.value,4);
 assert.equal(recovered.result.states[3],'failure');assert.equal(recovered.result.winner,1);
 assert.equal(failed.result.winner,-1);assert.equal(failed.result.ok,false);
 assert.ok(failed.result.states.every(s=>s==='failure'));
 assert.equal(pair.result.winner,1);
 const controller=new AbortController(),events=[];
 const run=runBrowserPlan(e,state,controller.signal,step=>events.push(step.phase));
 controller.abort();await assert.rejects(run,{name:'AbortError'});
 assert.deepEqual(events,Array(4).fill('running'));
});
test('alarm schedule respects transient failure count, limits and exponential delays',async()=>{
 const state=exampleCatalog().find(e=>e.mode===56).state;
 const [fixed,exponential,failed]=await Promise.all([{},{mode:72},{tries:1,misses:2}].map(extra=>runBrowserPlan(e,{...state,spacing:100,...extra})));
 assert.deepEqual(fixed.result.history.map(h=>h.delay),[100,100,0]);
 assert.deepEqual(exponential.result.history.map(h=>h.delay),[100,200,0]);
 assert.equal(fixed.result.ok,true);assert.equal(failed.result.status,-8);
});

test('catch runs only the recoverable fallback and timeout distinguishes the winning timer',async()=>{
 const sample=exampleCatalog().find(e=>e.mode===57).state;
 const run=async patch=>{
   const phases=[];
   const data=await runBrowserPlan(e,{...sample,...patch},new AbortController().signal,step=>phases.push(step.phase));
   return {...data,phases};
 };
 const [recovered,hit,fatal,slow,fast]=await Promise.all([
   run({}),run({catchCase:1}),run({catchCase:2}),run({mode:58,delivery:100,limitMs:5}),run({mode:58,delivery:10,limitMs:500})
 ]);
 assert.equal(recovered.result.value,42);assert.deepEqual(recovered.phases,['running','failure','running','success']);
 assert.equal(hit.result.value,1);assert.equal(hit.phases.at(-1),'skipped');
 assert.equal(fatal.result.defect,-7);assert.equal(fatal.phases.at(-1),'skipped');
 assert.equal(slow.reason,'timeout');assert.equal(slow.result.status,-8);
 assert.equal(fast.result.ok,true);
});

test('collection, schedules and scope examples expose real results and finalizer order',async()=>{
 const s=exampleCatalog().find(e=>e.mode===59).state;
 const run=async(mode,x={})=>(await runBrowserPlan(e,{...s,mode,...x})).result;
 const [mapped,partition,validation,valid,scope,limited,eventual]=await Promise.all([
  run(59),run(67),run(68),run(68,{validCase:1}),run(70,{scopeCase:2}),run(65,{budget:0}),run(66,{misses:1})
 ]);
 assert.deepEqual(mapped.values,[29,18,23]);
 assert.deepEqual(partition.values,[1,3,5]);assert.deepEqual(partition.errors,[-2,-4]);assert.equal(partition.ok,true);
 assert.deepEqual(validation.errors,[-1,-3]);assert.equal(validation.status,-1);assert.equal(valid.ok,true);
 assert.deepEqual(scope.released,['logger','cache','database']);assert.equal(scope.defect,-12);
 assert.equal(limited.history.length,1);assert.equal(eventual.history.length,2);
 const controller=new AbortController(),released=[];
 const pending=runBrowserPlan(e,{...s,mode:70},controller.signal,step=>{
   if(step.phase==='success'&&step.i===1)controller.abort();
   if(step.phase==='released')released.push(step.name);
 });
 await assert.rejects(pending,{name:'AbortError'});assert.deepEqual(released,['cache','database']);
});

test('native plan operators preserve failure channels, branch lazily and bound iteration',()=>{
 const run=(mode,changes={})=>readExample(e,{...exampleCatalog().find(x=>x.mode===mode).state,...changes});
 assert.deepEqual(run(80,{value:21,mapOperation:2,operand:2}),result(0,42));
 assert.deepEqual(run(81,{planKind:1,operand:99}),result(99,0));
 assert.deepEqual(run(81,{planKind:2,operand:99}),result(7,0,0,7));
 assert.deepEqual(run(85,{planKind:1,nextStatus:9}),result(7,0));
 assert.deepEqual(run(96,{planKind:2}),result(0,42));
 assert.deepEqual(run(102,{mapOperation:3,nextValue:0}),result(-2,0));
 assert.deepEqual(run(111,{nextStatus:5,otherStatus:-2}),result(5,0,-2));
 assert.deepEqual(run(111,{planKind:1,otherStatus:-2}),result(7,0));
 assert.deepEqual(run(115,{times:65}),result(-3,0));
 assert.deepEqual(run(116,{value:1,times:4,mapOperation:2,operand:2}),result(0,16));
 assert.deepEqual(run(131,{planKind:2}),result(7,0));
});
test('all native runtime recipes call declared Mikasa methods through WASM',async()=>{
 const {catalog,execute,program}=await import('./assets/effect-runtime.js');
 const source=await readFile(new URL('../std/native_effect.mika',import.meta.url),'utf8');
 const block=source.split('class EffectRuntime {')[1].split('\n}')[0];
 const methods=new Map([...block.matchAll(/EffectResult (\w+)\(([^)]*)\)/g)].map(([,name,params])=>[name,params?params.split(',').length:0]));
 assert.equal(methods.size,219);
 assert.equal(catalog.length,75);
 assert.deepEqual(new Set(catalog.flatMap(x=>x.names)),new Set(methods.keys()));
 for(const sample of catalog){
   for(const [name,...args] of sample.steps)assert.equal(args.length,methods.get(name),name);
   for(const n of [1,4,50]){
     const code=program(sample,n);
     assert.match(code,/from @effect/);assert.doesNotMatch(code,/@js|require\(/);
     assert.ok(code.includes('println(rt.close())'));
     const rows=await execute(e,sample,n);
     assert.equal(rows.at(-1).status,0,sample.id);
     if(sample.id==='stream')assert.deepEqual(rows.slice(-3).map(x=>x.value),[n*2,n*2+2,n*2+4]);
     if(sample.id==='conflict')assert.equal(rows[4].status,-12);
     if(sample.id==='release')assert.deepEqual(rows.slice(-2).map(x=>x.value),[42,n]);
     if(sample.id==='ttl')assert.equal(rows.at(-1).value,n+1);
     if(sample.id==='deferred')assert.deepEqual(rows.map(x=>x.status),[0,-8,0,-2,0]);
     if(sample.id==='scope')assert.equal(rows.at(-2).status,-10);
   }
 }
});
test('interrupted examples release their private session and cannot reuse closed handles',async()=>{
 const {catalog,execute}=await import('./assets/effect-runtime.js');
 for(let i=0;i<70;i++)await assert.rejects(execute(e,catalog[0],4,()=>{throw Error('stop')}),/stop/);
 const call=(id,op,a=0,b=0)=>Number(e.session(BigInt(id),BigInt(op),BigInt(a),BigInt(b)));
 const ids=Array.from({length:64},()=>call(0,0));
 assert.ok(ids.every(id=>id>0));
 assert.equal(call(0,0),-9);
 for(const id of ids){
   assert.equal(call(id,136,1,65),-3);
   assert.equal(call(id,1),0);
   assert.equal(call(id,110,1,42),-2);
 }
});
test('running capsules stay horizontal while their internal highlight moves',async()=>{
 const css=await readFile(new URL('./assets/effect-playground.css',import.meta.url),'utf8');
 assert.doesNotMatch(css,/effect-spin|fx-swim/);
 assert.match(css,/effect-capsule::after\{[^}]+effect-sheen/);
});
test('race first returns a fast failure, delay waits and timeouts and retries select a fallback',async()=>{
 const run=async(mode,patch={})=>(await runBrowserPlan(e,{...exampleCatalog().find(x=>x.mode===mode).state,...patch})).result;
 for(const mode of [73,74]){
   const first=await run(mode,{raceCase:1});
   assert.equal(first.status,-7);
   assert.equal(first.winner,mode===73?1:3);
 }
 assert.equal((await run(75,{delivery:1})).value,42);
 assert.equal((await run(76,{delivery:150,limitMs:1})).value,42);
 assert.equal((await run(76,{delivery:1,limitMs:150})).value,0);
 assert.equal((await run(77,{tries:1,misses:1})).value,42);
 assert.equal((await run(77,{tries:1,misses:0})).value,1);
});

test('commands have identical selectors across Mikasa, the Rust backend and the lab',async()=>{
 const file=path=>readFile(new URL(path,import.meta.url),'utf8');
 const mika=await file('../std/native_effect.mika');
 const rust=await file('../std/native_effect_commands.rs');
 const browser=await file('./assets/effect-runtime.js');
 const commands=(source,pattern)=>Object.fromEntries([...source.matchAll(pattern)].map(([,name,op])=>[name,Number(op)]));
 const actual=commands(mika,/EffectResult (\w+)\([^\n]*return __effect_step\(self.handle,(\d+),/g);
 assert.equal(new Set(Object.values(actual)).size,219);
 assert.deepEqual(commands(rust,/^    (\w+)\(.*\) = (\d+);/gm),actual);
 assert.deepEqual(commands(browser,/^  (\w+): (\d+),/gm),actual);
});
test('runtime captures plans at fork and registration, and pending fibers are cancellable',async()=>{
 const {execute}=await import('./assets/effect-runtime.js');
 const steps=[
  ['suspend',1,7],['plan_log',2],['open_scope'],['add_finalizer',1],['fork_child',1,10],
  ['suspend',1,99],['close_scope'],['log_at',0],['join',1],['log_at',1],
  ['never'],['advance',100],['join',2],['interrupt_fiber',2],['join',2]
 ];
 const rows=await execute(e,{steps},4);
 assert.equal(rows[7].value,7);assert.equal(rows[8].value,7);assert.equal(rows[9].value,7);
 assert.equal(rows[12].status,-8);assert.equal(rows[14].status,-10);
});

test('typed Fx examples execute closures with captures and distinct success and error types in WASM',async()=>{
 const {typedCatalog,execute,program}=await import('./assets/effect-runtime.js');
 assert.equal(typedCatalog.length,28);
 for(const n of [1,4,8,10,12,13,50]){
   const expected={map:[n,n+3,2*(n+3)],bool:[n,10,n>=10],apply:[n,3,n*n+3],
     catch:[n,n>12?-7:5*n,n>12?0:5*n],flat_map:[n,n+1,5*(n+1)],zip_with:[n,n*3,n*3+5],
     filter:[n,8,n<8?n-8:n],provide:[n,n*5,(n+2)*5],recover:[-7,true,n],combine:[n,n>=10,n>=10?n+3:n],
     closure:[n,n+4,n+10],dispatch:[n,n+3,n*3],plan:[n,3*n+1,4*n+2],
     record:[n,8,n>8?8-n:n*5],rejection:[n,Math.max(0,n-8),Math.min(8,n)],
     recursive:[n,3,n*3],nested:[n,n<=16,n>16?-2:n>8?-7:n*5],heap:[n,n*5,n+32],cycle:[n,n+1,n],
     collect:[3,n>8?0:1,n>8?3:2],heap_result:[n,1,n>16?-2:n>8?-7:n*2],
     boxed:[n,n+3,n<=8],boxed_vector:[n,2*n,3*n],boxed_result:[n,8,n<=8?n*5:0],
     scoped:[n,true,true],region:[1,2,n>8?2:1],region_loop:[n,n*2,0],boxed_closure:[n,n+4,n+10]};
   for(const demo of typedCatalog){
     assert.deepEqual((await execute(e,demo,n)).map(r=>r.value),expected[demo.id],demo.id);
     const code=program(demo,n);
     assert.ok(code.startsWith('import { Fx') && code.includes(' } from @effect'));
     assert.ok(code.includes('n = '+n+'\n'));
     assert.doesNotMatch(code,/@js|EffectRuntime/);
   }
 }
 const recovered=await execute(e,typedCatalog.find(s=>s.id==='catch'),13);
 assert.deepEqual(recovered.map(row=>row.status),[0,-7,0]);
 assert.throws(()=>program(typedCatalog[0],0),RangeError);
 await assert.rejects(execute(e,typedCatalog[0],51),RangeError);
 assert.equal(e.typed_demo(-1,1n,0),-(1n<<63n));
});

test('native heap preserves aliases, traces cycles and invalidates collected IDs',()=>{
 const call=(id,op,a=0,b=0)=>Number(e.session(BigInt(id),BigInt(op),BigInt(a),BigInt(b)));
 const h=call(0,0),second=call(0,0);
 try{
   const root=call(h,240),left=call(h,240),right=call(h,240),foreign=call(second,240);
   assert.equal(call(root,243,0,foreign),-2);
   assert.equal(call(h,248,foreign),-2);
   assert.equal(call(left,243,0,right),0);
   assert.equal(call(right,243,0,left),0);
   assert.equal(call(root,243,1,left),0);
   assert.equal(call(left,241,1,99),0);
   assert.equal(call(h,248,root),0);
   assert.equal(call(root,246,1),left);
   assert.equal(call(left,244,1),0);
   assert.equal(call(left,-1,1),99);
   assert.equal(call(left,250,256),-3);
   assert.equal(call(left,250,255),1);
   assert.equal(call(left,251,0),255);
   assert.equal(call(root,247,1),1);
   assert.equal(call(h,248,root),2);
   assert.equal(call(left,241,2,1),-2);
   assert.equal(call(h,249),1);
   assert.notEqual(call(h,240),left);
 }finally{assert.equal(call(h,1),0);assert.equal(call(second,1),0)}
});

test('automatic regions release more nodes than the heap capacity and isolate older graphs',()=>{
 const call=(id,op,a=0,b=0)=>Number(e.session(BigInt(id),BigInt(op),BigInt(a),BigInt(b)));
 const h=call(0,0),foreign=call(0,0);
 try{
   const root=call(h,240),outside=call(foreign,240);
   for(let i=0;i<2200;i++){
     const mark=call(h,253),a=call(h,240),b=call(h,240);
     assert.ok(a>0 && b>a);
     assert.equal(call(a,243,0,b),0);
     assert.equal(call(b,243,0,a),0);
     assert.equal(call(h,254,mark),2);
     assert.equal(call(a,245,0),-2);
   }
   assert.equal(call(h,249),1);
   assert.equal(call(foreign,249),1);
   assert.equal(call(outside,241,1,3),0);
   const start=call(h,253),child=call(h,240),inner=call(h,253),leaf=call(h,240);
   assert.equal(call(child,243,1,leaf),0);
   assert.equal(call(h,254,inner),0);
   assert.equal(call(root,243,1,child),0);
   assert.equal(call(h,254,start),0);
   assert.equal(call(h,249),3);
   assert.equal(call(h,254,-1),-2);
 }finally{call(h,1);call(foreign,1)}
});
