import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, mkdir, readdir, readFile, writeFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { runInNewContext } from 'node:vm';
import test from 'node:test';

const script=await readFile(new URL('./assets/mikasa.js',import.meta.url),'utf8');
const sandbox={navigator:{},document:{querySelectorAll(){return []},querySelector(){return null}},window:{}};
runInNewContext(script,sandbox);
const {createGuideSearchIndex,guideSnippet}=sandbox;

test('lexical body quotations and code outrank mere prefix matches, with accent/alias and real anchors',()=>{
 const data={version:1,locale:'pt-br',pages:[
  ['/mikasa/docs/pt-br/types/','Tipos','tipos inferência'],
  ['/mikasa/docs/pt-br/autocomplete/','Autocompletar','automatic autocomplete'],
  ['/mikasa/docs/pt-br/time/','Tempo','relógio native-time'],
  ['/mikasa/docs/pt-br/guides/','Guia','guia']
 ],sections:[
  [0,'generic','Generics','A citação publicada: phantom marca o tipo. Um exemplo usa auto e autoValue.'],
  [1,'editor','Editor','Autofocus automático e sugestões.'],
  [2,'clock','Relógio','O prazo é monotônico e independe do relógio civil.'],
  [3,'other','Outros','phantom aparece somente aqui.']
 ]};
 const engine=createGuideSearchIndex(data);
 const auto=engine.search('AUTO');assert.equal(auto.items[0].href,'/mikasa/docs/pt-br/types/#generic');assert.equal(auto.items[0].exact,true);
 assert.match(auto.items[0].snippet,/auto/);assert.ok(auto.items.some(x=>x.href.includes('autocomplete')),'related prefix is retained');
 const phrase=engine.search('phantom marca');assert.equal(phrase.items.length,1);assert.equal(phrase.items[0].heading,'Generics');assert.match(phrase.items[0].snippet,/phantom marca/);
 assert.equal(engine.search('monotonico').items[0].href,'/mikasa/docs/pt-br/time/#clock');
 assert.equal(engine.search('native-time').items[0].href,'/mikasa/docs/pt-br/time/#clock');
 assert.equal(engine.search('phantom inexistente').related,true);
 assert.equal(engine.search('abcdefg').items.length,0);
 assert.equal(engine.search('&&&').items.length,0);
 const duplicate=createGuideSearchIndex({version:1,pages:[['/mikasa/docs/type/','Phantom','phantom']],sections:[[0,'title','Phantom',''],[0,'quote','First quote','The real phantom paragraph is long enough to summarize this guide.'],[0,'different','Other','A separate phantom section has a different real description.']]});
 const unique=duplicate.search('phantom').items;assert.equal(unique.length,2);assert.equal(unique[0].href,'/mikasa/docs/type/#title');assert.ok(unique.some(x=>x.href.endsWith('#different')));

 const distant='Introdução: '+('uma frase bem longa. '.repeat(30))+'phantom marca o tipo real e não o título.';
 const snippet=guideSnippet(distant,['phantom']);assert.ok(snippet.startsWith('…'));assert.ok(snippet.includes('phantom marca o tipo real'));assert.ok(snippet.length<220);
});

test('generated corpus indexes final HTML quotes and syntax spans, separates locales, and only uses real anchors',async()=>{
 const root=await mkdtemp(join(tmpdir(),'mikasa-index-fixture-'));
 const assets=join(root,'assets');const en=join(root,'docs','types');const pt=join(root,'docs','pt-br','types');
 try{
  await Promise.all([mkdir(assets,{recursive:true}),mkdir(en,{recursive:true}),mkdir(pt,{recursive:true})]);
  const page=(lang,title,body)=>`<!doctype html><html lang="${lang}"><head><title>${title}</title></head><body><aside><nav class="docs-guide-list"><a aria-current="page" href="./">Alias do guia</a><a href="/noise/">sidebar-noise</a></nav></aside><article class="prose"><nav class="breadcrumbs">breadcrumb-noise</nav><h1 id="real">${title}</h1><p>Hello</p>${body}</article></body></html>`;
  await writeFile(join(en,'index.html'),page('en','Types','<h2 id="real-quote">Quote</h2><blockquote>Only <code><span>phan</span><span>tom</span></code> inside this quote.</blockquote><pre><code><span>auto</span> answer</code></pre><button>button-noise</button><h3>No anchor</h3><p>real text</p>'));
  await writeFile(join(pt,'index.html'),page('pt-br','Tipos','<h2 id="citação">Citação</h2><blockquote>Relógio monotônico.</blockquote>'));
  const python=process.env.PYTHON||(process.platform==='win32'?'py':'python3');
  const builder=fileURLToPath(new URL('./document/search_index.py',import.meta.url));
  execFileSync(python,[builder,root]);
  const files=(await readdir(assets)).sort();assert.equal(files.length,2);
  const english=JSON.parse(await readFile(join(assets,files.find(f=>f.startsWith('guide-search-en-'))),'utf8'));
  const portuguese=JSON.parse(await readFile(join(assets,files.find(f=>f.startsWith('guide-search-pt-br-'))),'utf8'));
  assert.equal(english.pages[0][0],'/mikasa/docs/types/');assert.match(english.pages[0][2],/Alias do guia/);
  assert.equal(portuguese.pages[0][0],'/mikasa/docs/pt-br/types/');
  const quote=english.sections.find(x=>x[1]==='real-quote'&&x[2]==='Quote');assert.ok(quote);assert.match(quote[3],/phantom inside this quote/);assert.match(quote[3],/auto answer/);
  assert.ok(!JSON.stringify(english).includes('sidebar-noise'));assert.ok(!JSON.stringify(english).includes('breadcrumb-noise'));assert.ok(!JSON.stringify(english).includes('button-noise'));
  const unanchored=english.sections.find(x=>x[2]==='No anchor');assert.equal(unanchored[1],'real-quote');
  const result=createGuideSearchIndex(portuguese).search('monotonico').items[0];assert.equal(result.href,'/mikasa/docs/pt-br/types/#cita%C3%A7%C3%A3o');
  assert.match(await readFile(join(en,'index.html'),'utf8'),new RegExp(`name="mikasa-doc-search" content="/mikasa/assets/${files.find(f=>f.startsWith('guide-search-en-'))}`));
  // Rerun from identical authored input: same digest/asset bytes.
  execFileSync(python,[builder,root]);assert.deepEqual((await readdir(assets)).sort(),files);assert.equal(((await readFile(join(en,'index.html'),'utf8')).match(/name="mikasa-doc-search"/g)||[]).length,1);
 }finally{await rm(root,{recursive:true,force:true});}
});

test('qualified module searches prioritize the named manual',()=>{
 const index=createGuideSearchIndex({version:1,pages:[
  ['/mikasa/docs/intro/','Introduction',''],
  ['/mikasa/docs/native-uikit/','@uikit — Desktop','']
 ],sections:[[0,'example','uikit','UIkit'],[1,'api','Widgets','Window controls']]});
 assert.match(index.search('@uikit').items[0].href,/native-uikit/);
});
