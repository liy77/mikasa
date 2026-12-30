import test from 'node:test';
import assert from 'node:assert/strict';
import {cp,mkdir,mkdtemp,readFile,rm,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {tmpdir} from 'node:os';
import {renderSocialMetadata,renderSocialPreviews} from './social-preview.mjs';

const project='https://liy77.github.io/mikasa/';
const markup=(locale,title,description,canonical)=>`<!doctype html><html lang="${locale}"><head><meta name="description" content="${description}"><title>${title}</title><meta property="og:image" content="old.png"><meta name="twitter:card" content="summary">${canonical?`<link rel="canonical" href="${canonical}">`:''}</head><body></body></html>`;
const property=(html,key)=>new RegExp('<meta (?:property|name)="'+key+'" content="([^"]*)">').exec(html)?.[1];

test('home card uses absolute versioned PNG and complete crawler metadata, without duplicate tags',()=>{
 const html=renderSocialMetadata(markup('en','Mikasa &amp; Astra','Compile &quot;native&quot; code.',project),'index.html',{home:'abc123'});
 assert.equal(property(html,'og:title'),'Mikasa &amp; Astra');
 assert.equal(property(html,'og:description'),'Compile &quot;native&quot; code.');
 assert.equal(property(html,'og:url'),project);
 assert.equal(property(html,'og:locale'),'en_US');
 const image=project+'assets/social-home.png?v=abc123';
 assert.equal(property(html,'og:image'),image);
 assert.equal(property(html,'twitter:image'),image);
 assert.equal(property(html,'og:image:secure_url'),image);
 assert.equal(property(html,'og:image:type'),'image/png');
 assert.equal(property(html,'og:image:width'),'1200');
 assert.equal(property(html,'og:image:height'),'630');
 assert.equal(property(html,'twitter:card'),'summary_large_image');
 assert.ok(property(html,'og:image:alt'));
 assert.equal((html.match(/property="og:image"/g)||[]).length,1);
 assert.equal((html.match(/name="twitter:card"/g)||[]).length,1);
 assert.equal(renderSocialMetadata(html,'index.html',{home:'abc123'}).replace(/\s+/g,' '),html.replace(/\s+/g,' '));
});

test('localized docs and benchmark previews retain canonical URLs, titles and descriptive metadata',()=>{
 const page=renderSocialMetadata(markup('pt-br','Guia de tipos | Mikasa','Tipos &amp; valores.',project+'docs/pt-br/types/'),'docs/pt-br/types/index.html',{});
 assert.equal(property(page,'og:title'),'Guia de tipos | Mikasa');
 assert.equal(property(page,'og:description'),'Tipos &amp; valores.');
 assert.equal(property(page,'og:locale'),'pt_BR');
 assert.equal(property(page,'og:url'),project+'docs/pt-br/types/');
 assert.equal(property(page,'og:image'),project+'assets/social-docs-pt-br.png');
 for(const [lang,prefix] of [['en',''],['pt-br','pt-br/']]){
  const path='docs/'+prefix+'native-effect/';
  const lab=renderSocialMetadata(markup(lang,'Effect','Guide',project+path),path+'index.html',{});
  assert.equal(property(lab,'og:image'),project+'assets/social-effect-'+lang+'.png');
  assert.equal(property(lab,'twitter:image'),property(lab,'og:image'));
  assert.match(property(lab,'og:title'),/@effect/);
  assert.match(property(lab,'og:description'),prefix?/concorrência/:/concurrency/);
 }
 const bench=renderSocialMetadata(markup('pt-BR','Medições | Mikasa','antiga',project+'docs/pt-br/benchmarks/'),'docs/pt-br/benchmarks/index.html',{});
 assert.equal(property(bench,'og:title'),'Medições de desempenho | Mikasa');
 assert.match(property(bench,'description'),/Compare tempos de compilação/);
 assert.equal(property(bench,'og:description'),property(bench,'description'));
 assert.equal(property(bench,'og:image'),project+'assets/social-benchmarks-pt-br.png');
 const en=renderSocialMetadata(markup('en','Mikasa benchmarks','old',project+'docs/benchmarks/'),'docs/benchmarks/index.html',{});
 assert.match(property(en,'og:title'),/Native AOT performance/);
 assert.match(property(en,'og:description'),/binary sizes/);
 assert.equal(property(en,'og:image'),project+'assets/social-benchmarks-en.png');
});

test('all social images are 1200×630 PNGs; shared English aliases are indexable by crawlers but canonicalized',async t=>{
 const dir=await mkdtemp(join(tmpdir(),'mikasa-social-test-'));
 t.after(()=>rm(dir,{recursive:true,force:true}));
 await mkdir(join(dir,'assets'));await mkdir(join(dir,'docs','benchmarks'),{recursive:true});
 await writeFile(join(dir,'index.html'),markup('en','Mikasa','Native machine code.',project));
 await writeFile(join(dir,'docs','index.html'),markup('en','Docs','Documentation.',project+'docs/'));
 await writeFile(join(dir,'docs','benchmarks','index.html'),markup('en','Benchmarks','Performance.',project+'docs/benchmarks/'));
 for(const card of ['home','docs-en','docs-pt-br','effect-en','effect-pt-br','benchmarks-en','benchmarks-pt-br','why-en','why-pt-br']){
  const asset='social-'+card+'.png';
  await cp(new URL('./assets/'+asset,import.meta.url),join(dir,'assets',asset));
  const image=await readFile(join(dir,'assets',asset));
  assert.equal(image.subarray(0,8).toString('hex'),'89504e470d0a1a0a');
  assert.equal(image.readUInt32BE(16),1200);assert.equal(image.readUInt32BE(20),630);
  assert.ok(image.length>10000&&image.length<1024*1024);
 }
 await renderSocialPreviews(dir);
 const alias=await readFile(join(dir,'docs','en','benchmarks','index.html'),'utf8');
 assert.equal(property(alias,'og:url'),project+'docs/benchmarks/');
 assert.match(property(alias,'og:image'),/social-benchmarks-en\.png\?v=[a-f0-9]{12}$/);
 assert.match(alias,/name="robots" content="noindex"/);
 assert.match(alias,/http-equiv="refresh" content="0;url=https:\/\/liy77\.github\.io\/mikasa\/docs\/benchmarks\/"/);
 assert.match(alias,/rel="canonical" href="https:\/\/liy77\.github\.io\/mikasa\/docs\/benchmarks\/"/);
});
