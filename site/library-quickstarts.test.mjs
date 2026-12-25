import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {legacyLibraryGuides,legacyMarkdown,moduleSections} from './library-guides.mjs';

test('portable quickstarts show a short real native-first example before the API in both locales',()=>{
  const modules=['array','vec','option','result','default','ops','fmt','primitive','error','panic','generic_collections','fs','mem','alloc','ptr','ascii','char','str','hash'];
  for(const module of modules){
    const guide=legacyLibraryGuides.find(g=>g.module===module);
    assert.ok(guide, module);
    assert.ok(guide.quickstartFirst && guide.conformanceExample && guide.manualLinkOnly, module);
    assert.ok(guide.demo.split('\n').length<=9,module);
    assert.equal((guide.demo.match(/from @/g)||[]).length,module==='fmt'?2:1,module);
    if(module==='fmt') assert.ok(guide.demo.includes('from @text_data'));
    assert.ok(guide.demo.includes('from @'+module),module);
    for(const locale of ['en','pt-br']){
      const sections=moduleSections(readFileSync(new URL('../docs/'+locale+'/stdlib-reference.md',import.meta.url),'utf8'));
      const page=legacyMarkdown(guide,locale,sections,'# Details\nMUST_NOT_EMBED_MANUAL','MUST_NOT_EMBED_CONFORMANCE');
      assert.ok(page.indexOf(String.fromCharCode(96,96,96)+'mika')<page.indexOf(locale==='en'?'## API and compatibility':'## API e compatibilidade'),module);
      assert.ok(page.includes(guide.demo));
      assert.ok(page.includes(guide.example));
      assert.ok(page.includes(guide.manual));
      assert.ok(!page.includes('MUST_NOT_EMBED_'),module);
    }
  }
});
