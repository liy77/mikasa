import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {markdown, guides} from './reference.mjs';

const read=p=>readFileSync(new URL(p,import.meta.url),'utf8');
test('UIKit manual documents every public Window method and navigable sections in both locales',()=>{
 const source=read('../std/native_easy_uikit.mika');
 const methodsFor=name=>{const body=source.split('class '+name+' {')[1].split('\nclass ')[0];return [...body.matchAll(/^    (?:static )?\w+ (\w+)\(/gm)].map(m=>m[1]);};
 const methods=methodsFor('Window');
 const sceneMethods=methodsFor('Scene3D');
 assert.ok(methods.length>=30&&sceneMethods.length>=15);
 assert.equal(guides.filter(g=>g.key==='native-uikit').length,1);
 for(const locale of ['en','pt-br']){
  const doc=read('../docs/'+locale+'/native-uikit.md');
  const html=markdown(doc,locale);
  const toc=[...html.matchAll(/href="#([^"]+)"/g)].map(m=>m[1]);
  assert.ok(toc.length>=9,'manual index in '+locale);
  for(const id of toc)assert.ok(html.includes('id="'+id+'"'),locale+' '+id);
  for(const method of methods)assert.match(doc,new RegExp('\\x60(?:Window::)?'+method+'\\('),locale+' '+method);
  for(const method of sceneMethods)assert.match(doc,new RegExp('\\x60(?:Scene3D::|scene\\.)?'+method+'\\('),locale+' Scene3D.'+method);
  assert.match(html,/src="\/mikasa\/assets\/uikit-dashboard.png"/);
  assert.match(doc,/SignalBridge/);
  assert.match(doc,/desktop_glass/);
  assert.match(read('./docs/'+(locale==='en'?'':'pt-br/')+'mocidaui/index.html'),new RegExp('/mikasa/docs/'+(locale==='en'?'':'pt-br/')+'native-uikit/'));
 }
});
