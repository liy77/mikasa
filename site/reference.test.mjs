import test from 'node:test';
import assert from 'node:assert/strict';
import {markdown, appendGuideNav, guides} from './reference.mjs';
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
   assert.equal(extended.split('\n').length,1+guides.filter(g=>g.after==='stdlib-reference').length);
 }
});
