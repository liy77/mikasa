import test from 'node:test';
import assert from 'node:assert/strict';
import {markdown, appendGuideNav, guides} from './reference.mjs';
import {allLibraries, nativeLibraryGuides, moduleSections, catalogMarkdown} from './library-guides.mjs';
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
    assert.ok(content.length>1000,lib.key);
  }
 }
 assert.equal(new Set(allLibraries.map(l=>l.key)).size,allLibraries.length);
});
test('all named native service wrappers are covered by their separate ABI guides',()=>{
 const modules={
   native_buffer:'native_services_buffer.md',native_net:'native_services_net.md',
   native_io:'native_services_io.md',native_data:'native_services_data.md',
   native_mqtt:'native_services_mqtt.md',native_quic:'native_services_quic.md',
   native_tls:'native_services_tls.md',native_http:'native_services_http.md',
   native_system:'native_services_system.md'
 };
 let count=0;
 for(const [module,guide] of Object.entries(modules)){
   const source=readFileSync(new URL('../std/'+module+'.mika',import.meta.url),'utf8');
   const signatures=[...source.matchAll(/^func\s+\w+\s+(\w+)\s*\(/gm)].map(m=>m[1]);
   count+=signatures.length;
   for(const locale of ['en','pt-br']){
     const md=readFileSync(new URL('../docs/'+locale+'/'+guide,import.meta.url),'utf8');
     for(const name of signatures)assert.ok(new RegExp('\\b'+name+'\\s*\\(').test(md),locale+' '+module+': '+name);
   }
 }
 assert.ok(count>=166,'native service catalogue regressed');
});
