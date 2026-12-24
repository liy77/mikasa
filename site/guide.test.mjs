import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { runInNewContext } from 'node:vm';
import test from 'node:test';

const script = await readFile(new URL('./assets/mikasa.js', import.meta.url), 'utf8');
test('mobile guides collapse and relocate their existing links; desktop restores them', () => {
  const extras={children:[],append(node){this.children.push(node);node.parent=this}};
  const summary={focus(){}};
  const media={matches:true,addEventListener(type,fn){assert.equal(type,'change');this.change=fn}};
  const events={};
  const nav={before(anchor){anchor.original='header'}};
  const github={before(anchor){anchor.original='tools'}};
  const body={dataset:{}};
  const guideBody={append(node){assert.equal(node,extras)}};
  const disclosure={open:true,dataset:{},querySelector(selector){return selector==='summary'?summary:guideBody},addEventListener(type,fn){events[type]=fn}};
  const toc={dataset:{},open:true,addEventListener(type,fn){events.toc=fn}};
  runInNewContext(script,{
    navigator:{},
    document:{
      body,
      querySelector(selector){return ({'.guide-disclosure':disclosure,'.main-nav':nav,'.header-tools .github-link':github,'.page-toc':toc})[selector]},
      createElement(){return extras},
      createComment(){return {after(node){node.parent=this.original}}}
    },
    window:{matchMedia(){return media}}
  });
  assert.equal(disclosure.open,false);assert.equal(toc.open,false);
  assert.equal(nav.parent,extras);assert.equal(github.parent,extras);assert.equal(body.dataset.docsNav,'mobile');
  disclosure.open=true;events.keydown({key:'Escape',target:{matches:()=>false}});assert.equal(disclosure.open,false);
  toc.open=true;events.toc({target:{closest:()=>true}});assert.equal(toc.open,false);
  media.matches=false;media.change();
  assert.equal(disclosure.open,true);assert.equal(toc.open,true);
  assert.equal(nav.parent,'header');assert.equal(github.parent,'tools');assert.equal(body.dataset.docsNav,'desktop');
  media.matches=true;media.change();assert.equal(disclosure.open,false);assert.equal(nav.parent,extras);
});
