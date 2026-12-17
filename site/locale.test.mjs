import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync,readdirSync} from 'node:fs';

const docs=new URL('./docs/',import.meta.url);
const read=url=>readFileSync(url,'utf8');

test('each English guide links to its Portuguese counterpart and back',()=>{
  const routes=['',...readdirSync(docs,{withFileTypes:true}).filter(d=>d.isDirectory()&&d.name!=='pt-br').map(d=>d.name+'/')];
  for(const route of routes){
    const en=new URL(route+'index.html',docs), pt=new URL('pt-br/'+route+'index.html',docs);
    for(const [source,target,lang] of [[en,pt,'pt-BR'],[pt,en,'en']]){
      const html=read(source);
      const links=[...html.matchAll(/<a\s[^>]*>/g)].map(m=>m[0]);
      assert.ok(links.some(a=>a.includes('hreflang="'+lang+'"')&&new URL(a.match(/href="([^"]+)"/)[1]+'index.html',source).href===target.href),'Missing counterpart on '+source.pathname);
    }
  }
});

test('repository references have two languages and keep runnable examples unchanged', () => {
  const root = new URL('../docs/', import.meta.url);
  const references = readdirSync(root).filter(name =>
    name.endsWith('.md') && name !== 'README.md' && !name.startsWith('TODO'));
  const examples = text => [...text.matchAll(/^```[^\n]*\n[\s\S]*?^```[^\n]*/gm)]
    .map(match => match[0].replaceAll('\r\n', '\n'));

  for (const name of [...references, 'classes.md']) {
    const en = read(new URL('en/' + name, root));
    const pt = read(new URL('pt-br/' + name, root));
    const reference = name === 'classes.md' ? en : read(new URL(name, root));
    assert.ok(en.includes('(../pt-br/' + name + ')'), 'Missing Portuguese link: ' + name);
    assert.ok(pt.includes('(../en/' + name + ')'), 'Missing English link: ' + name);
    assert.deepEqual(examples(en), examples(reference), 'Changed English example: ' + name);
    assert.deepEqual(examples(pt), examples(reference), 'Changed Portuguese example: ' + name);
  }
});
