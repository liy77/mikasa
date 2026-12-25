import test from 'node:test';
import assert from 'node:assert/strict';
import {markdown, appendGuideNav, guides, refreshClassGuide} from './reference.mjs';
import {allLibraries, nativeLibraryGuides, moduleSections, catalogMarkdown, rawServiceGuides, rawServiceSymbols, documentsSymbol} from './library-guides.mjs';
import {readFileSync} from 'node:fs';
test('examples are escaped, labels are escaped and counterpart links stay on Pages',()=>{
 const text='# Borrow & inspect\n\n[Português](../pt-br/cli-reference.md)\n\n- [`mikasa fix`](#mikasa-fix)\n\n## mikasa fix\n\n```text\n<&> $&\n```';
 const html=markdown(text,'en');
 assert.match(html,/href="\/mikasa\/docs\/pt-br\/cli-reference\/"/);
 assert.match(html,/id="mikasa-fix"/);
 assert.match(html,/<pre><code data-lang="text">&lt;&amp;&gt; \$&amp;/);
 assert.match(html,/<li><a href="#mikasa-fix"><code>mikasa fix<\/code>/);
 assert.throws(()=>markdown('[x](javascript:alert)','en'));
 assert.throws(()=>markdown('```sh\nunclosed','en'));
});

test('safe local documentation screenshots render as responsive images, external embeds do not',()=>{
 const html=markdown('![Real capture & "labels"](https://liy77.github.io/mikasa/assets/terminal-dashboard.png)','en');
 assert.match(html,/<figure class="doc-screenshot"><a class="doc-screenshot-link" href="\/mikasa\/assets\/terminal-dashboard\.png"><img src="\/mikasa\/assets\/terminal-dashboard\.png" alt="Real capture &amp; &quot;labels&quot;" loading="lazy" decoding="async">/);
 assert.doesNotMatch(markdown('![remote](https://other.example/image.png)','en'),/<img\b/);
 const fixture=readFileSync(new URL('../examples/native/terminal_dashboard.mika',import.meta.url),'utf8').replaceAll('\r','').trimEnd();
 for(const locale of ['en','pt-br']){
  const doc=readFileSync(new URL('../docs/'+locale+'/native-terminal.md',import.meta.url),'utf8').replaceAll('\r','');
  assert.ok(doc.includes('```mikasa\n'+fixture+'\n```'));
  assert.match(markdown(doc,locale),/<img src="\/mikasa\/assets\/terminal-dashboard\.png"/);
 }
});

test('both class guides publish the current inheritance contract and preserve examples',()=>{
 for(const locale of ['en','pt-br']) {
   const route=locale==='en'?'classes/':'pt-br/classes/';
   const html=readFileSync(new URL('./docs/'+route+'index.html',import.meta.url),'utf8');
   const md=readFileSync(new URL('../docs/'+locale+'/classes.md',import.meta.url),'utf8');
   const updated=refreshClassGuide(html,md,locale);
   for(const word of ['extends','implements','override','virtual','final','abstract','super']) assert.ok(updated.includes(word),locale+' '+word);
   assert.ok(updated.includes('class="compare"'));
   assert.ok(!updated.includes('does not introduce inheritance'));
   assert.ok(!updated.includes('Isso não adiciona herança'));
 }
});

test('there is one async guide and its code is the same runnable fixture for both languages',()=>{
 const fixture=readFileSync(new URL('../examples/native/task_await_syntax.mika',import.meta.url),'utf8').replaceAll('\r','').trimEnd();
 assert.deepEqual(guides.filter(g=>['async','native-tasks','native-async-syntax','async-rust'].includes(g.key)).map(g=>g.key),['async']);
 for(const locale of ['en','pt-br']) {
   const doc=readFileSync(new URL('../docs/'+locale+'/native_services_tasks.md',import.meta.url),'utf8').replaceAll('\r','');
   assert.ok(doc.includes('```mika\n'+fixture+'\n```'));
   const prefix='/mikasa/docs/'+(locale==='en'?'':'pt-br/');
   for(const alias of ['native_services_tasks.md','native-async-syntax.md','async-rust.md']) assert.ok(markdown('[async]('+alias+')',locale).includes('href="'+prefix+'async/"'));
 }
});

test('new native library guides are discoverable in both localized menus',()=>{
 for(const locale of ['en','pt-br']) {
   const prefix='/mikasa/docs/'+(locale==='en'?'':'pt-br/');
   const marker='<a data-reference-nav href="'+prefix+'stdlib-reference/">'+guides.find(g=>g.key==='stdlib-reference')[locale==='en'?'en':'pt']+'</a>';
   const extended=appendGuideNav(marker,locale);
   for(const key of ['stdlib-numeric','concurrency','native-time','native-collections','native-streams','derives','debugging-library']) {
     assert.ok(extended.includes('href="'+prefix+key+'/"'));
     assert.ok(markdown('[guide]('+guides.find(g=>g.key===key).file+')',locale).includes('href="'+prefix+key+'/"'));
   }
   assert.equal(appendGuideNav(extended,locale),extended);
   assert.ok(!extended.includes(String.fromCharCode(92)+'n'), 'guide nav must not emit literal backslash-n text');
   const routes=[...extended.matchAll(/data-reference-nav href="([^"]+)"/g)].map(m=>m[1]);
   assert.equal(new Set(routes).size,routes.length);
   assert.equal(routes.length,1+guides.filter(g=>g.after==='stdlib-reference'||g.after==='library-index').length);
   for(const lib of allLibraries) assert.ok(routes.includes(prefix+lib.key+'/'),lib.key);
 }
});

test('every module in the standard API has an individual localized route',()=>{
 const legacy=allLibraries.filter(l=>l.section);
 for(const locale of ['en','pt-br']){
  const ref=readFileSync(new URL('../docs/'+locale+'/stdlib-reference.md',import.meta.url),'utf8');
  const modules=moduleSections(ref);
  const api=[...modules.keys()].slice(3,-1);
  assert.deepEqual(new Set(api),new Set(legacy.map(l=>l.section)));
  const catalog=markdown(catalogMarkdown(locale),locale);
  const prefix='/mikasa/docs/'+(locale==='en'?'':'pt-br/');
  for(const lib of allLibraries)assert.ok(catalog.includes('href="'+prefix+lib.key+'/"'),lib.key);
  for(const lib of nativeLibraryGuides){
    const content=readFileSync(new URL('../docs/'+locale+'/'+lib.file,import.meta.url),'utf8');
    assert.ok(content.length>700,lib.key);
    if(lib.sharedApi){
      assert.ok(content.includes('('+lib.sharedApi+')'),locale+' '+lib.key+' must link to the shared signatures');
      assert.ok(markdown(content,locale).includes('href="'+prefix+'native-formats/"'),lib.key);
    }
  }
 }
 assert.equal(new Set(allLibraries.map(l=>l.key)).size,allLibraries.length);
});
test('new libraries have distinct public routes and correct aliases',()=>{
 const expected=[
  ['ws','native_services_ws.md','@ws'],['pubsub','native_services_pubsub.md','@pubsub'],
  ['zlib-fast','native_services_zlib_fast.md','@zlib_fast'],['zip','native_services_zip.md','@zip'],
  ['native-math','native-math.md','@math'],['native-formats','native-formats.md','@formats'],
  ['native-easy-formats','native-easy-formats.md',null],
  ['native-json-documents','native-json-documents.md','@json_native'],
  ['native-toml-documents','native-toml-documents.md','@toml'],
  ['native-kson-documents','native-kson-documents.md','@kson'],
  ['native-xml-documents','native-xml-documents.md','@xml'],
  ['macros','macros.md',null],['native-reflect','native_reflect.md','@reflect'],
  ['lib-ws','library-module-ws.md','@ws_legacy'],['lib-json','library-module-json.md','@json']
 ];
 for(const [key,file,alias] of expected){
   const guide=allLibraries.find(g=>g.key===key);
   assert.equal(guide?.file,file,key);
   if(alias)for(const lang of ['en','pt'])assert.ok(guide[lang].includes(alias),guide[lang]);
   for(const locale of ['en','pt-br']){
     const prefix='/mikasa/docs/'+(locale==='en'?'':'pt-br/');
     assert.ok(markdown('[guide]('+file+')',locale).includes('href="'+prefix+key+'/"'));
   }
 }
});
test('all public raw service wrappers are covered by their canonical ABI guides',()=>{
 const loader=readFileSync(new URL('../crates/astra-vm/src/loader.rs',import.meta.url),'utf8');
 let count=0;
 for(const guide of rawServiceGuides()){
   const source=readFileSync(new URL('../std/'+guide.module+'.mika',import.meta.url),'utf8');
   const names=rawServiceSymbols(guide,loader,source);
   count+=names.length;
   for(const locale of ['en','pt-br']){
     const md=readFileSync(new URL('../docs/'+locale+'/'+guide.file,import.meta.url),'utf8');
     for(const name of names)assert.ok(documentsSymbol(guide,md,name),locale+' '+guide.module+': '+name);
   }
 }
 assert.ok(count>=166,'native service catalogue regressed');
});

test('CLI help is a native expandable detail; localized labels and escaped output',()=>{
 const md='<!-- cli-help:start -->\n\x60\x60\x60text\nUsage: mikasa <FILE>\n\x60\x60\x60\n<!-- cli-help:end -->';
 assert.match(markdown(md,'pt-br'),/<details class="cli-help"><summary>Opções completas \(--help\)<\/summary>.*Usage: mikasa &lt;FILE&gt;/s);
 assert.match(markdown(md,'en'),/Full options \(--help\)/);
 assert.throws(()=>markdown('<!-- cli-help:start -->','en'),/Unclosed CLI help block/);
});
