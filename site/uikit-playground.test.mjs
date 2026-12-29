import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile,mkdtemp,mkdir,writeFile,rm} from 'node:fs/promises';
import {join} from 'node:path';
import {tmpdir} from 'node:os';
import createModule from './assets/mocida/mui-web.js';
import {compileUIKit,examples,UIKitSyntaxError,MAX_SOURCE_BYTES} from './assets/uikit-playground-compiler.js';
import {renderUIKitPlayground} from './uikit-playground.mjs';

const wasm=await readFile(new URL('./assets/mocida/mui_web.wasm',import.meta.url));
async function runtime(program){
  const compiled=compileUIKit(program);
  // Instantiate the very same WASM used by the actual browser host. No
  // replacement widget model or hand-written JS layout oracle is involved.
  const module=await createModule({noInitialRun:true,instantiateWasm(imports,receive){
    WebAssembly.instantiate(wasm,imports).then(({instance,module})=>receive(instance,module));return {};
  }});
  const call=(name,args)=>{const f=module.cwrap('mui_'+name,'string',args);return(...values)=>JSON.parse(f(...values))};
  const resources=call('resources',['string'])(compiled.source);
  assert.deepEqual(resources,[]);
  const model=call('mount',['string'])(compiled.source);
  assert.ok(!model.error,model.error+'\n'+compiled.source);
  return {compiled,model,event:call('event',['number','number','string']),resize:call('resize',['number','number'])};
}
const program=body=>'import { Window } from @uikit\nfunc main() {\n app = Window::new("Test", 480, 440)\n'+body+'\n app.show()\n app.close()\n}';

test('real WASM mounts all localized presets from actual UIKit source',async()=>{
  for(const locale of ['en','pt'])for(const sample of examples(locale)){
    const {model,compiled}=await runtime(sample.code);
    assert.equal(model.width,compiled.width);
    assert.equal(model.height,compiled.height);
    assert.equal(model.fonts.length,0);
    assert.ok(model.nodes.length>=3);
    assert.ok(model.nodes.every(n=>[1,2,3,4,5,6,7,8,9,10,11,32,70,90,92].includes(n.kind)));
    if(sample.id==='anchor'){
      const rect=model.nodes.find(n=>n.kind===70&&n.w===160),text=model.nodes.find(n=>n.text=== (locale==='pt'?'Camada':'Layer'));
      assert.ok(rect.x>240&&rect.y>100,'bottom-trailing alignment calculated by WASM');
      assert.ok(text.x>rect.x&&text.y>rect.y,'layer children share the real alignment axis');
    }
  }
});
test('both palettes fit the WASM form and keep explicit sample colors',async()=>{
  for(const theme of ['dark','light'])for(const locale of ['en','pt'])for(const sample of examples(locale,theme)){
    const {model}=await runtime(sample.code);
    assert.deepEqual(model.background.slice(0,3),theme==='dark'?[18,18,21]:[241,236,228]);
    for(const n of model.nodes){
      // Scroll children have local coordinates and may extend past the viewport.
      if(n.parent>=0){
        const parent=model.nodes[n.parent];
        assert.equal(parent.kind,9);
        assert.ok(n.x>=0 && n.x+n.w<=parent.w && n.y>=0 && n.y+n.h<=parent.content,sample.id);
        continue;
      }
      assert.ok(n.x>=0 && n.x+n.w<=model.width && n.y>=0 && n.y+n.h<=model.height,sample.id);
    }
    if(sample.id==='anchor')assert.ok(model.nodes.some(n=>n.kind===70&&n.color===0xffd51d3b));
  }
});
test('counter, button event, slider event and text input mutate actual WASM signals',async()=>{
  let r=await runtime(examples('en')[1].code);
  let index=r.model.nodes.findIndex(n=>n.text==='+');
  let result=r.event(index,1,'');
  assert.ok(result.nodes.some(n=>n.text==='4'));
  index=result.nodes.findIndex(n=>n.text==='OK');
  result=r.event(index,1,'');
  const clicked=r.compiled.events.find(e=>e.id===1);
  assert.equal(result.signals[clicked.signal],1);
  r=await runtime(examples('en')[0].code);
  const slider=r.model.nodes.findIndex(n=>n.kind===4),binding=r.compiled.events.find(e=>e.id===42);
  assert.equal(r.event(slider,82,'').signals[binding.signal],82);
  const input=r.model.nodes.findIndex(n=>n.kind===5);
  assert.equal(r.event(input,0,'Ana').nodes[input].text,'Ana');
});
test('editing code changes WASM geometry and text, not a JS mock',async()=>{
  const a=await runtime(program('app.widget_json("Rectangle","", "{\\"width\\":120,\\"height\\":48,\\"background\\":\\"#112233\\"}")\napp.text("Before", 20, 16777215)'));
  const b=await runtime(program('app.widget_json("Rectangle","", "{\\"width\\":240,\\"height\\":64,\\"background\\":\\"#112233\\"}")\napp.text("After", 24, 16777215)'));
  assert.equal(a.model.nodes.find(n=>n.kind===70&&n.h===48).w,120);
  assert.equal(b.model.nodes.find(n=>n.kind===70&&n.h===64).w,240);
  assert.ok(b.model.nodes.some(n=>n.text==='After'&&n.size===24));
  assert.ok(b.model.nodes.every(n=>n.text!=='Before'));
});
test('supported control/layout methods also mount the real web form',async()=>{
  const body=[
    'app.root_layout("VStack", "{\\"padding\\":10,\\"spacing\\":6,\\"alignment\\":\\"stretch\\",\\"width\\":\\"Window.width\\",\\"height\\":\\"Window.height\\"}")',
    'app.toggle("Enabled", true)',
    'app.checkbox("Check", false)',
    'app.text_area("Notes", 220, 60)',
    'app.begin_container("VStack","{\\"alignment\\":\\"stretch\\",\\"spacing\\":4}")',
    'app.spacer(8)',
    'app.divider(4210752)',
    'app.widget_json("Spinner","","{\\"radius\\":12}")',
    'app.end_container()',
    'app.rectangle(100,40,16711680)'
  ].join('\n');
  const {model}=await runtime(program(body));
  for(const kind of [3,8,32,92,70])assert.ok(model.nodes.some(n=>n.kind===kind));
});
test('only literals, named approved controls and restricted JSON can reach WASM',async()=>{
  const reject=[
    'app.widget_json("WebView","","{\\"url\\":\\"https://example.com\\"}")',
    'app.widget_json("Image","file.png","{}")',
    'app.widget_json("Text","secret","{\\"onClick\\":\\"command()\\"}")',
    'app.widget_json("Text","x","{\\"anchor\\":\\"bottomRight\\\"}")',
    'app.widget_json("Text","x","{\\"__proto__\\":{}}")',
    'app.text("${network()}",16,16777215)',
    'app.background(System::env("HOME"))',
    'app.text("ok", 10 + 2, 16777215)',
    'app.button_event("A",100,40,1)\napp.button_event("B",100,40,1)',
    'app.begin_hstack("{}")\napp.text("missing explicit width",18,16777215)\napp.end_container()',
    'app.begin_zstack("{}")',
    'app.end_container()',
    'other.text("x",16,16777215)',
    'app.text("x",16,16777215)\napp.root_layout("VStack","{}")',
    'app.show()\napp.text("x",16,16777215)',
    'app.text("x",16,16777215); evil()'
  ];
  for(const body of reject)assert.throws(()=>compileUIKit(program(body)),UIKitSyntaxError,body);
  assert.throws(()=>compileUIKit(' '.repeat(MAX_SOURCE_BYTES+1)),UIKitSyntaxError);
  // A literal that looks like code remains a single harmless text label.
  const text='Price $20"); WebView("https://example.com")';
  const {model}=await runtime(program('app.text('+JSON.stringify(text)+', 16, 16777215)'));
  assert.equal(model.nodes.filter(n=>n.kind===1).length,1);
  assert.equal(model.nodes.find(n=>n.kind===1).text,text);
});
test('staging embeds accessible, localized playground in the dedicated guides',async()=>{
  const stage=await mkdtemp(join(tmpdir(),'uikit-stage-'));
  try{
    for(const path of ['docs/native-uikit','docs/pt-br/native-uikit','assets/mocida'])await mkdir(join(stage,path),{recursive:true});
    for(const path of ['docs/native-uikit/index.html','docs/pt-br/native-uikit/index.html'])await writeFile(join(stage,path),'<html><head></head><article><h1>UIKit</h1></article></html>');
    for(const path of ['uikit-playground.js','uikit-playground-compiler.js','uikit-playground-client.js','uikit-playground-worker.js','uikit-playground-runtime.js','uikit-playground-highlight.js','uikit-playground.css','mocida/mui_web.wasm'])await writeFile(join(stage,'assets',path),'fixture');
    await renderUIKitPlayground(stage);
    for(const [locale,phrase] of [['','Live @uikit playground'],['pt-br/','Playground @uikit ao vivo']]){
      const html=await readFile(join(stage,'docs',locale,'native-uikit','index.html'),'utf8');
      assert.ok(html.includes(phrase));assert.match(html,/textarea id="uikit-editor"/);
      assert.match(html,/label class="uikit-column-title" for="uikit-editor"/);
      assert.match(html,/data-uikit-status role="status" aria-live="polite"/);
      assert.match(html,/data-uikit-preset/);assert.match(html,/assets\/uikit-playground.js/);
      assert.match(html,/assets\/uikit-playground.css/);
    }
  }finally{await rm(stage,{recursive:true,force:true})}
});

test('bounded worker runtime executes real WASM and rejects invalid events',async()=>{
  const {createRuntime,capWasm,MAX_WASM_PAGES}=await import('./assets/uikit-playground-runtime.js');
  const r=await createRuntime(examples('en')[0].code,new Uint8Array(wasm));
  const idx=r.frame.nodes.findIndex(n=>n.kind===5);
  assert.equal(r.event(idx,0,'Ana').nodes[idx].text,'Ana');
  assert.throws(()=>r.event(idx,0,'a'.repeat(4097)),/oversized/);
  assert.throws(()=>r.event(999,0,''),/invalid/i);
  await assert.rejects(createRuntime('x'.repeat(16385),new Uint8Array(wasm)),UIKitSyntaxError);
  const capped=capWasm(new Uint8Array(wasm));
  let instance;
  await createModule({noInitialRun:true,instantiateWasm(imports,receive){
    WebAssembly.instantiate(capped,imports).then(result=>{instance=result.instance;receive(result.instance,result.module)});return {};
  }});
  const memory=Object.values(instance.exports).find(x=>x instanceof WebAssembly.Memory);
  assert.ok(memory);
  memory.grow(MAX_WASM_PAGES-memory.buffer.byteLength/65536);
  assert.equal(memory.buffer.byteLength,64*1024*1024);
  assert.throws(()=>memory.grow(1),RangeError);
});
test('syntax highlight preserves source text and never interprets HTML',async()=>{
  const {highlightSource}=await import('./assets/uikit-playground-highlight.js');
  const source='import { Window } from @uikit // hello\napp.text("<script>",16,true)';
  const segments=highlightSource(source);
  assert.equal(segments.map(x=>x[1]).join(''),source);
  assert.ok(segments.some(([c,s])=>c==='string'&&s==='"<script>"'));
  assert.ok(segments.some(([c])=>c==='keyword'));assert.ok(segments.some(([c])=>c==='number'));
});

test('worker client enforces the startup deadline and terminates stale work',async t=>{
  const {isolatedPreview}=await import('./assets/uikit-playground-client.js');
  const original=globalThis.Worker;
  const workers=[];
  class WorkerFixture {
    constructor(){workers.push(this);this.terminated=false}
    postMessage(message){this.last=message}
    terminate(){this.terminated=true}
  }
  globalThis.Worker=WorkerFixture;
  t.after(()=>{if(original===undefined)delete globalThis.Worker;else globalThis.Worker=original});
  t.mock.timers.enable({apis:['setTimeout']});
  let failure;
  const preview=isolatedPreview(error=>{failure=error});
  const pending=preview.mount('source');
  const rejected=assert.rejects(pending,/time limit/i);
  t.mock.timers.tick(15000);
  await rejected;
  assert.equal(workers.length,1);
  assert.equal(workers[0].terminated,true);
  assert.equal(failure.code,'timeout');
  const replacement=isolatedPreview();
  const canceled=assert.rejects(replacement.mount('replacement'),/canceled/i);
  replacement.destroy();
  await canceled;
  assert.equal(workers[1].terminated,true);
});
test('typed constructors require explicit imports and use actual bounded WASM',async()=>{
  const typed='import { Window, Rectangle, Text } from @uikit\nfunc main(){ app=Window::new("Typed",480,360) app.widget(Rectangle::new(160,60,255)) app.widget(Text::new("Hello",24,16777215)) app.show() }';
  const r=await runtime(typed);
  assert.ok(r.model.nodes.some(n=>n.kind===70&&n.w===160&&n.h===60));
  assert.ok(r.model.nodes.some(n=>n.kind===1&&n.text==='Hello'));
  assert.throws(()=>compileUIKit(typed.replace(', Rectangle','')),UIKitSyntaxError);
  assert.throws(()=>compileUIKit(typed.replace('Rectangle::new','Rectangle::arbitrary')),UIKitSyntaxError);
  assert.throws(()=>compileUIKit(typed.replace('Rectangle::new(160','Rectangle::new(run()')),UIKitSyntaxError);
});

test('typed fill and bold use the actual bounded WebAssembly layout',async()=>{
  const source='import { Window, VStack, Align, Text, Color } from @uikit\nfunc main(){ app=Window::new("Typed",480,360) app.layout(VStack::fill(12,16,Align::stretch())) app.widget(Text::bold("Heading",24,Color::white())) app.show() }';
  const r=await runtime(source);
  assert.equal(r.model.width,480);assert.equal(r.model.height,360);
  assert.ok(r.model.nodes.some(n=>n.kind===1&&n.text==='Heading'&&n.bold));
});
test('ordinary UIKit guides use typed code snippets and retain advanced JSON API table',async()=>{
  for(const path of ['../docs/native-uikit.md','../docs/en/native-uikit.md','../docs/pt-br/native-uikit.md']){
    const source=await readFile(new URL(path,import.meta.url),'utf8');
    const snippets=[...source.matchAll(/```mikasa\n([\s\S]*?)```/g)].map(m=>m[1]);
    assert.ok(snippets.some(s=>s.includes('Anchor::bottom_right(8)')));
    assert.ok(snippets.every(s=>!s.match(/\.(?:widget_json|root_layout|begin_zstack|begin_container)\(/)));
    assert.ok(source.includes('widget_json(kind:'));
  }
});

test('every typed component appears in the gallery, and navigation sends real signals',async()=>{
  const samples=examples('en');
  const code=samples.map(s=>s.code).join('\n');
  const typed=await readFile(new URL('../std/native_easy_uikit.mika',import.meta.url),'utf8');
  for(const [,name,body] of typed.matchAll(/class (\w+) \{([\s\S]*?)\n\}/g)){
    if(/static (Widget|Layout) new\(/.test(body))assert.ok(code.includes(name+'::'),name);
  }
  const {createRuntime}=await import('./assets/uikit-playground-runtime.js');
  for(const [id,kind,value,expected] of [['menu',2,1,1],['tabs',10,2,2],['segments',11,0,0],['nav',90,1,1],['radio',90,1,3]]){
    const r=await createRuntime(samples.find(s=>s.id===id).code,wasm);
    const index=r.frame.nodes.findLastIndex(n=>n.kind===kind);
    if(kind===10||kind===11)assert.throws(()=>r.event(index,100,''),/event type/);
    const signals=r.event(index,value,'').signals;
    assert.equal(signals[id==='menu'?'ui_preview_2':'ui_preview_0'],expected,id);
  }
  const image=samples.find(s=>s.id==='image').code;
  assert.throws(()=>compileUIKit(image.replace('mikasa-bird.png','https://example.org/a.png')),UIKitSyntaxError);
});
