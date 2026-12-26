import test from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFile} from 'node:fs/promises';
import {annotateRecordedExamples} from './doc-examples.mjs';

const hash=s=>createHash('sha256').update(s).digest('hex');
const code=s=>'<pre><code data-lang="mikasa">'+s.replaceAll('&','&amp;').replaceAll('<','&lt;')+'</code></pre>';
const doc=(...parts)=>'<html><head></head><body>'+parts.join('')+'</body></html>';
const receipt={id:'test',page:'deprecation',locale:'pt-br',sourceHashes:[hash('pub func helper() {}'),hash('func main() { helper() }')],files:['helpers.mika','main.mika'],backend:'native',command:'mikasa run --backend native --no-services main.mika',stdout:'1\n2\n',stderr:'warning: deprecated: use safe <api>\n',exitCode:0,verifiedAlso:['vm']};
test('only the exact complete multi-file example gets a recorded-result disclosure',()=>{
 const html=annotateRecordedExamples(doc(code('pub func helper() {}'),code('func main() { helper() }'),code('func fragment() {}')),[receipt],'Mikasa test');
 assert.equal((html.match(/data-doc-example="test"/g)||[]).length,1);
 assert.ok(html.indexOf('data-doc-example="test"')>html.indexOf('func main()'));
 assert.ok(html.indexOf('data-doc-example="test"')<html.indexOf('func fragment()'));
 assert.match(html,/Ver saída registrada/);
 assert.match(html,/não executa código no navegador/);
 assert.match(html,/AOT nativo/);
 assert.match(html,/warning: deprecated: use safe &lt;api&gt;/);
 assert.match(html,/helpers.mika, main.mika/);
 assert.match(html,/Mesmos stdout, stderr e código de saída verificados com a VM/);
 assert.match(html,/data-example-mode="recorded"/);
 assert.doesNotMatch(html,/onclick|<script\b/);
});
test('stale source and duplicates fail instead of displaying unrelated output',()=>{
 assert.throws(()=>annotateRecordedExamples(doc(code('pub func helper() {}'),code('func main() { changed() }')),[receipt],'Mikasa'),/Missing or ambiguous/);
 assert.throws(()=>annotateRecordedExamples(doc(code('pub func helper() {}'),code('func main() { helper() }'),code('pub func helper() {}'),code('func main() { helper() }')),[receipt],'Mikasa'),/Missing or ambiguous/);
});
test('published receipts contain actual localized deprecation native stdout and diagnostics, with VM parity',async()=>{
 const data=JSON.parse(await readFile(new URL('./doc-examples.json',import.meta.url),'utf8'));
 assert.match(data.toolchainVersion,/Mikasa/i);assert.match(data.toolchainSha256,/^[0-9a-f]{64}$/);
 assert.ok(data.examples.length>=20);
 for(const locale of ['en','pt-br']){
  for(const [id,stdout,count] of [['deprecation-single','1\n1\n2\n',3],['deprecation-import','1\n2\n',1]]){
   const r=data.examples.find(x=>x.id===id&&x.locale===locale);
   assert.equal(r.stdout,stdout);assert.equal(r.backend,'native');assert.equal(r.exitCode,0);
   assert.equal(r.stderr.match(/warning:/g).length,count);assert.deepEqual(r.verifiedAlso,['vm']);
   if(id.endsWith('import'))assert.match(r.stderr,/deprecated: legacy: Use next instead/);
  }
 }
});
