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
 const guideNav={classList:{toggle(name,active){assert.equal(name,'guide-filtering');assert.equal(active,!!field.value)}},querySelectorAll(q){return q==='.docs-group'?[]:links},after(node){assert.equal(node,empty)}};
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

function scrollFixture(storage, {mode='desktop',locale='en',offset=0,blocked=false}={}) {
 const handlers={},bodyHandlers={},navHandlers={},detailsHandlers={},summaryHandlers={};
 const media={matches:mode==='mobile',addEventListener(type,fn){handlers.media=fn}};
 const body={scrollTop:0,clientHeight:300,getBoundingClientRect(){return {top:100,bottom:400}},addEventListener(t,fn){bodyHandlers[t]=fn}};
 const links=Array.from({length:80},(_,i)=>({
   pathname:'/mikasa/docs/'+locale+'/guide-'+i+'/',hidden:false,
   getBoundingClientRect(){const top=100+i*40+(i>=30?offset:0)-body.scrollTop;return {top,bottom:top+40}}
 }));
 const nav={querySelectorAll(){return links},addEventListener(t,fn){navHandlers[t]=fn}};
 const details={open:!media.matches,querySelector(){return {addEventListener(t,fn){summaryHandlers[t]=fn}}},addEventListener(t,fn){detailsHandlers[t]=fn}};
 const sandbox={navigator:{},document:{querySelectorAll(){return []},querySelector(){return null}},
   window:{matchMedia(){return media},requestAnimationFrame(fn){fn()},addEventListener(t,fn){handlers[t]=fn},
      sessionStorage:{getItem(k){if(blocked)throw Error('blocked');return storage.get(k)},setItem(k,v){if(blocked)throw Error('blocked');storage.set(k,v)}}},
   setTimeout,clearTimeout};
 runInNewContext(script,sandbox);
 const scroll=sandbox.setupGuideScroll(details,body,nav,locale);
 return {body,links,details,scroll,handlers,
   click(idx){navHandlers.click({target:{closest:()=>links[idx]}})},
   toggle(open){if(details.open && !open)summaryHandlers.click?.(); details.open=open;detailsHandlers.toggle()},
   scrollTo(top){body.scrollTop=top;bodyHandlers.scroll()}
 };
}
test('guide navigation preserves its visual anchor across pages, reloads and BFCache',()=>{
 const storage=new Map();
 const first=scrollFixture(storage);
 first.scrollTo(1810);first.click(49);
 const destination=scrollFixture(storage,{offset:24});
 destination.scroll.restore();
 assert.equal(destination.body.scrollTop,1834,'anchor survives a changed row height');
 destination.scrollTo(2340);destination.click(62);
 const reload=scrollFixture(storage,{offset:24});reload.scroll.restore();
 assert.equal(reload.body.scrollTop,2340);
 first.handlers.pageshow({persisted:true});
 assert.equal(first.body.scrollTop,2316,'BFCache reads most recent session storage, not stale local state');
 const pt=scrollFixture(storage,{locale:'pt-br'});pt.scroll.restore();
 assert.equal(pt.body.scrollTop,0,'locale scroll positions are independent');
});
test('mobile collapsed guides never reset saved scroll, search restores or anchors results',()=>{
 const storage=new Map();
 const first=scrollFixture(storage,{mode:'mobile'});
 first.toggle(true);first.scrollTo(2100);first.click(55);first.toggle(false);
 const next=scrollFixture(storage,{mode:'mobile'});
 next.scroll.restore();assert.equal(next.body.scrollTop,0,'closed list is not scrolled');
 next.toggle(true);assert.equal(next.body.scrollTop,2100);
 next.scroll.filter(true);assert.equal(next.body.scrollTop,0);
 next.scroll.filter(false);assert.equal(next.body.scrollTop,2100,'clear search restores previous full list');
 next.scroll.filter(true);next.click(73);
 const result=scrollFixture(storage,{mode:'mobile'});result.toggle(true);
 assert.equal(result.body.scrollTop,73*40,'search result becomes a stable unfiltered anchor');
 const desktop=scrollFixture(storage);desktop.scroll.restore();
 assert.equal(desktop.body.scrollTop,0,'desktop and mobile store separately');
});
test('guide scroll works without session storage permission',()=>{
 const page=scrollFixture(new Map(),{blocked:true});
 page.scrollTo(1500);page.click(39);page.scroll.filter(true);page.scroll.filter(false);
 assert.equal(page.body.scrollTop,1500);
});
test('guide search placement is independent of the collapsible list', async()=>{
 const layout=await readFile(new URL('./views/Guide.mui',import.meta.url),'utf8');
 const css=await readFile(new URL('./assets/mikasa.css',import.meta.url),'utf8');
 assert.ok(layout.indexOf('class: "guide-search"')<layout.indexOf('class: "guide-disclosure"'));
 assert.match(script,/headerTools\.before\(box\)/);
 assert.match(css,/\.docs-page \.header-inner > \.guide-search/);
 assert.match(css,/\.docs-page \.guide-body \{ overflow-y: auto/);
});

test('wide reading index moves one existing outline and tracks the current heading',()=>{
 const positions=[280,740,1120],attrs=[{}, {}, {}],events={};
 const links=positions.map((_,i)=>({
   getAttribute(name){assert.equal(name,'href');return '#section-'+i},
   setAttribute(name,value){attrs[i][name]=value},removeAttribute(name){delete attrs[i][name]}
 }));
 const headings=positions.map((_,i)=>({getBoundingClientRect(){return {top:positions[i]}}}));
 const wide={matches:true,addEventListener(type,fn){this.change=fn}};
 const mobile={matches:false};
 const toc={querySelectorAll(){return links},contains(){return false},before(){},open:false};
 const layout={dataset:{},querySelector(){return toc},append(node){assert.equal(node,toc);node.parent='rail'}};
 const origin={after(node){assert.equal(node,toc);node.parent='article'}};
 let frame;
 const doc={querySelectorAll(){return []},querySelector(s){
   if(s==='.guide-disclosure')return {querySelector(){return null}};
   if(s==='.docs-layout')return layout;
   if(s==='.site-header')return {getBoundingClientRect(){return {bottom:72}}};
 },getElementById(id){return headings[Number(id.replace('section-',''))]},createComment(){return origin}};
 runInNewContext(script,{navigator:{},document:doc,window:{
   matchMedia(q){return q.includes('min-width')?wide:mobile},
   requestAnimationFrame(fn){frame=fn},addEventListener(type,fn){events[type]=fn}
 }});
 assert.equal(toc.parent,'rail');assert.equal(layout.dataset.indexRail,'');assert.equal(toc.open,true);
 frame();assert.equal(attrs[0]['aria-current'],undefined);
 positions[0]=50;positions[1]=240;events.scroll();frame();
 assert.equal(attrs[0]['aria-current'],'location');
 positions[1]=90;events.scroll();frame();
 assert.equal(attrs[0]['aria-current'],undefined);assert.equal(attrs[1]['aria-current'],'location');
 wide.matches=false;mobile.matches=true;wide.change();
 assert.equal(toc.parent,'article');assert.equal(toc.open,false);assert.equal(layout.dataset.indexRail,undefined);
 assert.equal(attrs[1]['aria-current'],undefined);
 wide.matches=true;mobile.matches=false;wide.change();frame();
 assert.equal(toc.parent,'rail');assert.equal(toc.open,true);
});
