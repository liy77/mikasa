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
      querySelectorAll(){return []},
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

test('native guide search focuses, filters and navigates before optional WASM mount',()=>{
 const events={},fieldEvents={},buttonEvents={};
 let focused=0,selected=0,clicks=0;
 const field={value:'',focus(){focused++},select(){selected++},setAttribute(){},addEventListener(type,fn){fieldEvents[type]=fn}};
 const clear={setAttribute(){},addEventListener(type,fn){buttonEvents[type]=fn}};
 const box={hidden:true,querySelector(q){return q==='input'?field:clear}};
 const disclosure={open:false};
 const empty={setAttribute(){}};
 const labels=[{},{}];
 let links=[{textContent:'Números e coleções',click(){clicks++}},{textContent:'Threads nativas e sync',click(){clicks++}}];
 const guideNav={querySelectorAll(){return links},after(node){assert.equal(node,empty)}};
 const body={};
 const sidebar={querySelector(q){return ({'.guide-search':box,'.docs-guide-list':guideNav,'.guide-disclosure':disclosure,'.guide-body':body})[q]},querySelectorAll(){return labels}};
 runInNewContext(script,{navigator:{},document:{
   querySelectorAll(){return []},
   documentElement:{lang:'pt-br'},querySelector(q){return q==='.docs-sidebar'?sidebar:undefined},
   createElement(){return empty},addEventListener(type,fn){events[type]=fn}
 },window:{}});
 assert.equal(box.hidden,false);
 assert.equal(field.placeholder,'Buscar guias');
 let prevented=0;
 const slash={key:'/',target:{closest(){return null}},preventDefault(){prevented++}};
 events.keydown(slash);
 assert.equal(disclosure.open,true);assert.equal(focused,1);assert.equal(selected,1);assert.equal(prevented,1);
 events.keydown({...slash,ctrlKey:true});events.keydown({...slash,target:{closest(){return field}}});events.keydown({...slash,isComposing:true});
 assert.equal(prevented,1);
 field.value='numeros';fieldEvents.input();assert.equal(links[0].hidden,false);assert.equal(links[1].hidden,true);assert.ok(labels.every(l=>l.hidden));
 // Optional link mount can replace anchor nodes after initialization.
 links=links.map(link=>({...link}));
 field.value='sync';fieldEvents.input();assert.equal(links[0].hidden,true);assert.equal(links[1].hidden,false);
 fieldEvents.keydown({key:'Enter',preventDefault(){}});assert.equal(clicks,1);
 field.value='nao existe';fieldEvents.input();assert.equal(empty.hidden,false);assert.equal(empty.textContent,'Nenhum guia encontrado.');
 buttonEvents.click();assert.equal(field.value,'');assert.ok(links.every(l=>!l.hidden));assert.ok(labels.every(l=>!l.hidden));assert.equal(empty.hidden,true);
 field.value='sync';fieldEvents.input();fieldEvents.keydown({key:'Escape',preventDefault(){}});assert.equal(field.value,'');assert.ok(links.every(l=>!l.hidden));
});
