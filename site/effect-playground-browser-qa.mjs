// Optional real browser integration check: node site/effect-playground-browser-qa.mjs BUILT_SITE
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import os from 'node:os';
import http from 'node:http';
import {spawn} from 'node:child_process';

if(!process.argv[2])throw Error('Usage: node site/effect-playground-browser-qa.mjs BUILT_SITE');
const root=path.resolve(process.argv[2]);
const mime={'.html':'text/html; charset=utf-8','.css':'text/css','.js':'text/javascript','.json':'application/json','.wasm':'application/wasm','.svg':'image/svg+xml','.woff2':'font/woff2','.png':'image/png','.webp':'image/webp','.wav':'audio/wav'};
const server=http.createServer(async(req,res)=>{
 try{
  const url=new URL(req.url,'http://localhost');
  if(!url.pathname.startsWith('/mikasa/'))throw Error('outside project');
  let file=path.resolve(root,decodeURIComponent(url.pathname.slice(8)));
  if(file!==root&&!file.startsWith(root+path.sep))throw Error('outside root');
  if((await fs.stat(file)).isDirectory())file=path.join(file,'index.html');
  const data=await fs.readFile(file);
  res.writeHead(200,{'Content-Type':mime[path.extname(file)]||'application/octet-stream'});
  res.end(data);
 }catch{res.writeHead(404);res.end();}
});
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
const base='http://127.0.0.1:'+server.address().port+'/mikasa/docs/';
const profile=await fs.mkdtemp(path.join(os.tmpdir(),'mikasa-effect-qa-'));
const executable=process.env.MIKASA_BROWSER_BIN||(process.platform==='win32'?'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe':'chromium');
const browser=spawn(executable,['--headless=new','--disable-gpu','--no-first-run','--no-default-browser-check','--remote-debugging-port=0','--user-data-dir='+profile,'about:blank'],{stdio:'ignore',windowsHide:true});
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
const eventually=async(fn,label)=>{for(let i=0;i<180;i++){try{const value=await fn();if(value)return value;}catch{}await sleep(50);}throw Error('timeout '+label);};
let socket;
try {
 const port=await eventually(async()=>Number((await fs.readFile(path.join(profile,'DevToolsActivePort'),'utf8')).split('\n')[0]),'devtools');
 const page=(await (await fetch('http://127.0.0.1:'+port+'/json/list')).json()).find(x=>x.type==='page');
 socket=new WebSocket(page.webSocketDebuggerUrl);
 await new Promise((resolve,reject)=>{socket.addEventListener('open',resolve,{once:true});socket.addEventListener('error',reject,{once:true});});
 let id=0;const pending=new Map();const exceptions=[];
 socket.addEventListener('message',event=>{const x=JSON.parse(event.data);if(x.method==='Runtime.exceptionThrown')exceptions.push(x.params.exceptionDetails.text);if(pending.has(x.id)){const [resolve,reject]=pending.get(x.id);pending.delete(x.id);x.error?reject(x.error):resolve(x.result);}});
 const call=(method,params={})=>new Promise((resolve,reject)=>{const i=++id;pending.set(i,[resolve,reject]);socket.send(JSON.stringify({id:i,method,params}));});
 const js=async expression=>{const out=await call('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(out.exceptionDetails)throw Error(out.exceptionDetails.exception?.description||out.exceptionDetails.text);return out.result.value;};
 const openLibrary='const input=document.querySelector(".effect-library input");input.value="";input.dispatchEvent(new Event("input"));';
 const choose=selector=>js('(()=>{'+openLibrary+'document.querySelector('+JSON.stringify('.effect-matches '+selector)+').click()})()');
 const select=key=>choose('[data-kind="'+key+'"]');
 const change=(key,value)=>key==='mode'?choose('[data-id="'+value+'"]'):js('(()=>{const e=document.querySelector("[data-effect-field='+key+']");e.value='+JSON.stringify(String(value))+';e.dispatchEvent(new Event("change",{bubbles:true}));})()');
 const outcome=()=>js('Array.from(document.querySelectorAll(".effect-values dd")).map(n=>Number(n.textContent))');
 const run=()=>js('document.querySelector("[data-effect-run]").click()');
 await call('Runtime.enable');await call('Page.enable');
 await call('Page.addScriptToEvaluateOnNewDocument',{source:'window.effectPlayed=[];window.effectMedia=[];const realPlay=HTMLMediaElement.prototype.play;HTMLMediaElement.prototype.play=function(){const entry={src:this.src,volume:this.volume,played:false,ended:false};window.effectPlayed.push(this.src);window.effectMedia.push(entry);if(window.effectRejectedPlay){const name=window.effectRejectedPlay;window.effectRejectedPlay=null;return Promise.reject(new DOMException("QA simulated media rejection",name));}this.addEventListener("ended",()=>entry.ended=true,{once:true});const promise=realPlay.call(this);promise.then(()=>entry.played=true,()=>{});return promise;};'});
 // The landing page is also an entry point to both playgrounds.
 await call('Page.navigate',{url:base.replace(/docs\/$/,'')});
 await eventually(()=>js('document.querySelector(".source-switch:not([hidden]) button") !== null'),'home examples');
 await js('document.querySelector(".source-switch button:last-child").click()');
 await eventually(()=>js('document.querySelector(".workbench .counter button")?.getBoundingClientRect().width > 0'),'live counter');
 for(const theme of ['light','dark']){
   await js('document.documentElement.dataset.theme='+JSON.stringify(theme));
   const at=await js('(()=>{const a=document.querySelector(".kit-play");a.scrollIntoView({block:"center",behavior:"instant"});const box=a.getBoundingClientRect();return {x:box.x+10,y:box.y+10}})()');
   await call('Input.dispatchMouseEvent',{type:'mouseMoved',...at});
   await sleep(250);
   assert.ok(await js('document.querySelector(".kit-play").matches(":hover")'));
   const readable='(()=>{const s=getComputedStyle(document.querySelector(".kit-play"));return s.color!==s.backgroundColor})()';
   assert.ok(await js(readable),theme+' playground hover');
   await call('Input.dispatchMouseEvent',{type:'mouseMoved',x:0,y:0});
   await js('document.querySelector(".kit-play").focus()');
   await sleep(250);
   assert.ok(await js(readable),theme+' playground focus');
 }
 for(const locale of ['en','pt-br']){
  for(const width of [1440,390,320]){
   await call('Emulation.setDeviceMetricsOverride',{width,height:width>800?950:820,deviceScaleFactor:1,mobile:width<800});
   await call('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'no-preference'},{name:'prefers-color-scheme',value:'dark'}]});
   await call('Page.navigate',{url:base+(locale==='pt-br'?'pt-br/':'')+'native-effect/'});
   await eventually(()=>js('Boolean(document.querySelector("[data-effect-run]:not([disabled])") && document.querySelector(".effect-live-flow"))'),'WASM '+locale+' '+width);
   assert.ok(await js('document.querySelectorAll(".guide-section-toggle svg[aria-hidden=true]").length > 0'));
   if(await js('document.fullscreenEnabled')){
     assert.ok(await js('(()=>{const b=document.querySelector(".effect-header-tools .playground-expand"),icon=getComputedStyle(b,"::before");return b.title && (parseFloat(getComputedStyle(b).fontSize)>0 || (icon.display!=="none" && icon.content!=="none" && parseFloat(icon.fontSize)>0))})()'));
   }
   if(width===1440){
     assert.ok(await js('document.querySelector(".docs-guide-list a[aria-current]").getBoundingClientRect().height > 0'));
     assert.ok(await js('(()=>{const button=document.querySelector(".guide-section-toggle"), link=button.parentElement.nextElementSibling;button.click();const collapsed=getComputedStyle(link).display==="none";button.click();return collapsed&&getComputedStyle(link).display!=="none"})()'));
     if(await js('document.fullscreenEnabled')){
       const toggle=()=>call('Runtime.evaluate',{expression:'document.querySelector(".effect-playground .playground-expand").click()',userGesture:true});
       await toggle();
       await eventually(()=>js('document.fullscreenElement?.id==="effect-playground"'),'enter lab full screen');
       await toggle();
       await eventually(()=>js('!document.fullscreenElement'),'exit lab full screen');
     }
   }
   assert.equal(await js('document.querySelector(".effect-lesson").open'),false);
   await js('document.querySelector(".effect-lesson summary").click()');
   assert.equal(await js('document.querySelector(".effect-lesson").dataset.lesson'),'18');
   assert.match(await js('document.querySelector(".effect-lesson dd").textContent'),locale==='en'?/London/:/Londres/);
   await change("mode",6);
   assert.equal(await js('document.querySelector(".effect-lesson[open]").dataset.lesson'),'6');
   await js('document.querySelector(".effect-lesson summary").click()');
   assert.deepEqual(await outcome(),[0,10,0,0]);
   assert.equal(await js('document.querySelector(".effect-method").textContent'),'Effect::succeed');
   assert.equal(await js('document.querySelector(".effect-node:last-child b").textContent'),'10');
   await change("mode",2); // legacy recovery remains in the full selector
   assert.equal(await js('document.querySelector(".effect-method").textContent'),'recover');
   assert.equal(await js('document.querySelector(".effect-node:last-child b").textContent'),'42');
   assert.deepEqual(await outcome(),[0,42,0,0]);
   assert.equal(await js('window.effectPlayed.length'),0);
   await run();
   assert.equal(await js('window.effectPlayed.length'),0);
   const animations=await js('Array.from(document.querySelectorAll(".effect-values > div")).map(el=>({name:getComputedStyle(el).animationName,delay:getComputedStyle(el).animationDelay}))');
   assert.deepEqual(animations.map(x=>x.name),Array(4).fill('effect-card-enter'));
   assert.deepEqual(animations.map(x=>x.delay),['0.034s','0.068s','0.102s','0.136s']);
   assert.equal(await js('document.querySelector("[data-effect-output]").dataset.resultKind'),'success');
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-state-mark")).animationName'),'effect-success-pop');
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-check-stroke")).animationName'),'effect-check-draw');
   assert.equal(await js('document.querySelector("[data-effect-status]").getAttribute("aria-live")'),'polite');
   assert.equal(await js('document.querySelector("[data-effect-sound]").getAttribute("aria-pressed")'),'true');
   assert.equal(await js('document.querySelectorAll(".effect-library [role=combobox]").length'),1);
   assert.equal(await js('document.querySelectorAll(".effect-switch,.effect-tabs,.effect-demo-groups,.effect-shortcuts,[data-effect-field=mode]").length'),0);
   await js('document.querySelector(".effect-library input").focus()');
   assert.equal(await js('(()=>{const input=document.querySelector(".effect-library input");input.value="all_pure";input.dispatchEvent(new Event("input"));return document.querySelectorAll(".effect-matches button").length})()'),1);
   await js('(()=>{const input=document.querySelector(".effect-library input");input.value="";input.dispatchEvent(new Event("input"))})()');
   const press=async key=>{await call('Input.dispatchKeyEvent',{type:'keyDown',key,windowsVirtualKeyCode:({Enter:13,Escape:27,Home:36,ArrowDown:40,ArrowUp:38})[key]});await call('Input.dispatchKeyEvent',{type:'keyUp',key,windowsVirtualKeyCode:({Enter:13,Escape:27,Home:36,ArrowDown:40,ArrowUp:38})[key]});};
   assert.equal(await js('document.querySelector(".effect-library input").getAttribute("aria-expanded")'),'true');
   assert.equal(await js('document.querySelectorAll(".effect-matches button > svg").length'),233);
   assert.equal(await js('document.querySelectorAll(".effect-matches [role=group]").length'),23);
   assert.equal(await js('document.querySelectorAll(".effect-matches button small").length'),233);
   assert.ok(await js('document.querySelector(".effect-matches").scrollWidth<=document.querySelector(".effect-matches").clientWidth+1'));
   const filterCategory=label=>js('(()=>{const menu=document.querySelector(".effect-category-bar select");menu.value='+JSON.stringify(label)+';menu.dispatchEvent(new Event("change"));return document.querySelectorAll(".effect-matches button").length})()');
   assert.equal(await filterCategory(locale==='en'?'Heap & memory':'Heap e memória'),9);
   assert.equal(await filterCategory(''),233);
   assert.equal(await js('document.querySelectorAll(".effect-matches [data-kind=outcome] > svg").length'),120);
   assert.ok(await js('document.querySelector(".effect-matches").scrollHeight>document.querySelector(".effect-matches").clientHeight'));
   assert.ok(await js('document.documentElement.scrollWidth<=innerWidth+1'));
   for(const name of ['Effect::die','Effect::succeed','Effect::promise','Effect::sleep','Effect::sync','Effect::all','Effect::all_pure','Effect::try_promise','map','flat_map','or_else']){
     assert.ok(await js('Array.from(document.querySelectorAll(".effect-matches button")).some(e=>e.textContent.startsWith('+JSON.stringify(name)+'))'),name);
   }
   await press('Home');await press('Escape');
   assert.equal(await js('document.querySelector(".effect-library input").getAttribute("aria-expanded")'),'false');
   assert.deepEqual(await outcome(),[0,42,0,0]);
   // Actual trusted keyboard event executes rendered Visual Effect cues.
   await call('Input.insertText',{text:'and_then'});
   await press('ArrowDown');await press('ArrowUp');await press('Enter');
   assert.deepEqual(await outcome(),[7,0,0,0]);
   assert.equal(await js('document.querySelector(".effect-method").textContent'),'and_then');
   assert.match(await js('window.effectPlayed.at(-1)'),/effect-ui-failure\.wav/);
   await eventually(()=>js('window.effectMedia.at(-1).played'),'trusted failure sample decoded');
   assert.equal(await js('window.effectMedia.at(-1).volume'),.78);
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-state-mark")).animationName'),'effect-failure-nudge');
   assert.ok(await js('!!document.querySelector(".effect-node[data-state=failure] .effect-skull svg")'));
   const click=async selector=>{
     const pos=await js('(()=>{const e=document.querySelector('+JSON.stringify(selector)+');e.scrollIntoView({block:"center"});const r=e.getBoundingClientRect();return {x:r.left+r.width/2,y:r.top+r.height/2};})()');
     await call('Input.dispatchMouseEvent',{type:'mousePressed',...pos,button:'left',clickCount:1});await call('Input.dispatchMouseEvent',{type:'mouseReleased',...pos,button:'left',clickCount:1});
   };
   await click('[data-effect-sound]');
   assert.equal(await js('document.querySelector("[data-effect-sound]").getAttribute("aria-pressed")'),'false');
   const audioCount=await js('window.effectPlayed.length');
   await click('[data-effect-run]');
   assert.equal(await js('window.effectPlayed.length'),audioCount);
   await click('[data-effect-sound]');
   assert.match(await js('window.effectPlayed.at(-1)'),/effect-ui-click\.wav/);
   assert.equal(await js('window.effectMedia.at(-1).volume'),.72);
   const hearRun=async kind=>{
     const before=await js('window.effectMedia.length');await click('[data-effect-run]');
     await eventually(()=>js('window.effectMedia.length>='+String(before+2)+'&&window.effectMedia['+String(before+1)+'].played'),'run followed by '+kind);
     const cues=await js('window.effectMedia.slice('+String(before)+','+String(before+2)+')');
     assert.match(cues[0].src,/effect-ui-run\.wav/);assert.equal(cues[0].volume,.74);assert.equal(cues[0].played,true);assert.equal(cues[0].ended,true);
     assert.match(cues[1].src,new RegExp('effect-ui-'+kind+'\\.wav'));assert.equal(cues[1].volume,kind==='fatal'?.82:.78);
   };
   // Force an unsupported primary media response. The local CC0 fallback
   // plays once and still delivers the queued terminal sound; policy denials
   // must never cause a fallback playback attempt.
   const fallbackStart=await js('window.effectRejectedPlay="NotSupportedError";window.effectMedia.length');
   await click('[data-effect-run]');
   await eventually(()=>js('window.effectMedia.length==='+String(fallbackStart+3)+'&&window.effectMedia.at(-1).played'),'fallback run followed by terminal');
   const fallbackCues=await js('window.effectMedia.slice('+String(fallbackStart)+')');
   assert.match(fallbackCues[0].src,/effect-ui-run\.wav/);assert.equal(fallbackCues[0].played,false);
   assert.match(fallbackCues[1].src,/effect-run\.wav/);assert.equal(fallbackCues[1].played,true);
   assert.match(fallbackCues[2].src,/effect-ui-failure\.wav/);
   const policyStart=await js('window.effectRejectedPlay="NotAllowedError";window.effectMedia.length');
   await click('[data-effect-run]');
   await eventually(()=>js('window.effectMedia.length==='+String(policyStart+2)+'&&window.effectMedia.at(-1).played'),'policy rejection does not retry failed audio');
   const policyCues=await js('window.effectMedia.slice('+String(policyStart)+')');
   assert.match(policyCues[0].src,/effect-ui-run\.wav/);assert.match(policyCues[1].src,/effect-ui-failure\.wav/);
   await hearRun('failure');
   await change('mode',2);await hearRun('success');
   // Constructors and expanded plans produce actual shared WASM results.
   const capture=async name=>{if(!process.env.MIKASA_EFFECT_QA_SCREENSHOTS)return;const out=process.env.MIKASA_EFFECT_QA_SCREENSHOTS;await fs.mkdir(out,{recursive:true});const shot=await call('Page.captureScreenshot',{format:'png'});await fs.writeFile(path.join(out,name+'-'+locale+'-'+width+'.png'),Buffer.from(shot.data,'base64'));};
   await change('mode',7);assert.deepEqual(await outcome(),[7,0,0,7]);
   assert.equal(await js('document.querySelector("[data-effect-output]").dataset.resultKind'),'fatal');
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-state-mark")).animationName'),'effect-fatal-impact');
   assert.equal(await js('document.querySelector(".effect-node[data-state=fatal] .effect-kaboom").textContent'),'KABOOM!');
   assert.equal(await js('document.querySelectorAll(".effect-state-mark svg path").length'),1);await hearRun('fatal');
   await js('document.querySelector("[data-effect-output]").scrollIntoView({block:"center"})');await capture('effect-fatal-dark');
   await change('mode',6);assert.deepEqual(await outcome(),[0,10,0,0]);
   await change('mode',2);
   const sourceGlyph=await js('document.querySelector("[data-field=sourceKind] .effect-picker-value svg").innerHTML');
   await click('[data-field=sourceKind] .effect-picker-button');
   assert.equal(await js('document.querySelectorAll("[data-field=sourceKind] .effect-picker-option > svg").length'),2);await capture('effect-kind-dark');
   await click('[data-field=sourceKind] .effect-picker-option[data-operation="1"]');assert.deepEqual(await outcome(),[7,0,0,7]);
   assert.notEqual(await js('document.querySelector("[data-field=sourceKind] .effect-picker-value svg").innerHTML'),sourceGlyph);
   assert.equal(await js('document.querySelectorAll("[data-field=sourceKind] .effect-picker-value svg circle").length'),2);
   assert.match(await js('window.effectPlayed.at(-1)'),/effect-ui-fatal\.wav/);await eventually(()=>js('window.effectMedia.at(-1).played'),'fatal sample decoded');
   await change('sourceKind',0);assert.deepEqual(await outcome(),[0,42,0,0]);
   await change('mode',32);await change('status',0);await change('cleanup',-5);assert.deepEqual(await outcome(),[0,10,-5,0]);
   assert.equal(await js('document.querySelector("[data-effect-output]").dataset.resultKind'),'cleanup');
   await change('mode',33);assert.deepEqual((await outcome()).slice(0,4),[0,10,0,0]);assert.equal(await js('document.querySelector(".effect-values dd:last-of-type")!==null'),true);
   await change('status',7);await change('cleanup',0);
   await change('mode',14);assert.deepEqual(await outcome(),[0,23,0,0]);
   await click('[data-field=operation] .effect-picker-button');assert.equal(await js('document.querySelectorAll("[data-field=operation] .effect-picker-option > svg").length'),5);
   await click('[data-field=operation] .effect-picker-option[data-operation="3"]');
   await change('operation',3);await change('right',0);assert.deepEqual(await outcome(),[-2,0,0,0]);
   await change('operation',0);await change('right',2);
   await change('mode',15);assert.deepEqual(await outcome(),[0,23,42,2,0,0]);
   assert.match(await js('document.querySelector("[data-effect-code]").textContent'),/Effect::all_pure/);
   // The actual browser executes live host timers/Promises; UI remains
   // responsive and no synthetic or precomputed result is displayed.
   await change('mode',16);
   assert.equal(await js('document.querySelector("[data-effect-run]").disabled'),false);
   assert.equal(await js('document.querySelector(".effect-engine-badge").dataset.engine'),'browser');
   assert.equal(await js('document.querySelectorAll(".effect-values").length'),0);
   assert.match(await js('document.querySelector("[data-effect-code]").textContent'),/Effect::sleep/);
   await change('duration',600);await run();
   assert.equal(await js('document.querySelector("[data-effect-cancel]").hidden'),false);
   await js('window.livePending=document.querySelector(".effect-browser-pending");window.liveElapsed=livePending.querySelector("[data-effect-elapsed]")');
   await sleep(120);
   assert.ok(await js('window.livePending===document.querySelector(".effect-browser-pending")&&window.liveElapsed===livePending.querySelector("[data-effect-elapsed]")&&parseInt(liveElapsed.textContent)>0'));
   await eventually(()=>js('Boolean(document.querySelector(".effect-values"))'),'real sleep result');
   let browserResult=await outcome();assert.deepEqual(browserResult.slice(0,4),[0,0,0,0]);assert.ok(browserResult[4]>=600);
   assert.equal(await js('document.querySelector("[data-effect-cancel]").hidden'),true);
   await change('duration',350);await hearRun('success');browserResult=await outcome();assert.ok(browserResult[4]>=350);
   await change('duration',500);await run();await click('[data-effect-cancel]');
   assert.equal(await js('document.querySelector("[data-effect-cancel]").hidden'),true);
   assert.equal(await js('document.querySelectorAll(".effect-values").length'),0);
   assert.equal(await js('document.querySelector("[data-effect-output]").dataset.resultKind'),'cancelled');
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-state-mark")).animationName'),'effect-cancel-settle');
   await sleep(600);assert.equal(await js('document.querySelectorAll(".effect-values").length'),0);
   await change('mode',21);await change('duration',300);await change('timeout',20);await run();
   await eventually(()=>js('Boolean(document.querySelector(".effect-values"))'),'real timeout result');
   browserResult=await outcome();assert.deepEqual(browserResult.slice(0,4),[-8,0,0,0]);assert.ok(browserResult[4]>=20&&browserResult[4]<300);
   assert.equal(await js('document.querySelector("[data-effect-output]").dataset.resultKind'),'timeout');
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-state-mark")).animationName'),'effect-timeout-turn');
   await change('mode',17);await change('status',-7);await change('timeout',1000);await run();
   await eventually(()=>js('Boolean(document.querySelector(".effect-values"))'),'real rejected promise');
   assert.deepEqual((await outcome()).slice(0,4),[-7,0,0,-7]);
   assert.equal(await js('document.querySelector("[data-effect-output]").dataset.resultKind'),'fatal');
   assert.match(await js('document.querySelector("[data-effect-code]").textContent'),/Promise::pending/);
   await change('mode',30);await run();await eventually(()=>js('Boolean(document.querySelector(".effect-values"))'),'real recoverable rejection');
   assert.deepEqual((await outcome()).slice(0,4),[-7,0,0,0]);
   await change('status',0);await change('timeout',0);await run();
   await eventually(()=>js('Boolean(document.querySelector(".effect-values"))'),'real resolved promise');
   assert.deepEqual((await outcome()).slice(0,4),[0,10,0,0]);
   await change('timeout',25);
   await js('document.querySelector(".effect-scenarios button:last-child").click()');await run();
   await eventually(()=>js('document.querySelector("[data-effect-output]").dataset.resultKind==="timeout"'),'unsettled promise');
   assert.equal((await outcome())[0],-8);
   await js('document.querySelector(".effect-scenarios button").click()');
   await change('mode',18);
   const completed=label=>eventually(()=>js('Boolean(document.querySelector(".effect-live-board .effect-values"))'),label);
   const phases=()=>js('Array.from(document.querySelectorAll(".effect-live-flow .effect-node"),n=>n.dataset.state)');
   const choose=key=>js('document.querySelector(".effect-demo-tools [data-choice=\\"'+key+'\\"]").click()');
   // Replacing the state object must also rebind the unchanged default controls.
   await js('document.querySelector("[data-effect-reset]").click()');
   await choose(2);await run();
   const sheen=await js(`(()=>{
     const tile=document.querySelector('.effect-capsule');
     const animation=tile.getAnimations({subtree:true}).find(a=>a.animationName==='effect-sheen');
     if(!animation)return [];
     animation.pause();
     return [.25,.5,.75].map(t=>{
       animation.currentTime=t*animation.effect.getTiming().duration;
       const box=tile.getBoundingClientRect();
       return [getComputedStyle(tile).transform,box.width>box.height,
         Math.sign(Math.round(new DOMMatrix(getComputedStyle(tile,'::after').transform).e))];
     });
   })()`);
   assert.deepEqual(sheen,[['none',true,-1],['none',true,0],['none',true,1]]);
   assert.deepEqual(await phases(),['running','running','waiting','waiting','running']);
   await js('document.querySelector("[data-effect-cancel]").click()');
   assert.equal((await phases()).at(-1),'cancelled');
   await choose(0);
   const steps=await js('window.effectMedia.length');await click('[data-effect-run]');
   await completed('unbounded readings');
   await eventually(()=>js('window.effectMedia.slice('+steps+').filter(m=>m.src.includes("ui-click")&&m.played).length===4'),'one sound per completed task');
   assert.equal(await js('document.querySelector(".effect-values dd:last-child").textContent'),'true');
   assert.equal(await js('document.querySelector(".effect-live-flow .effect-node:last-child b").textContent'),'[27, 12, 21, 16]');
   await choose(1);
   await js('document.querySelector("[data-scenario=\\"1\\"]").click()');await run();await completed('stop on failure');
   assert.equal(await js('document.querySelectorAll(".effect-scene [data-state=skipped]").length'),2);
   assert.match(await js('document.querySelector("[data-effect-code]").textContent'),/Effect::all\(list\)/);
   await change('mode',54);await run();await completed('first success');
   assert.deepEqual(await phases(),['interrupted','interrupted','interrupted','success','success']);
   await change('mode',55);await run();await completed('payment failure');
   assert.deepEqual(await phases(),['success','success','failure','failure']);
   assert.equal(await js('document.querySelectorAll(".effect-live-board .effect-skull").length'),2);
   await change('mode',56);await run();await completed('retry');
   assert.equal(await js('document.querySelectorAll(".effect-live-track b").length'),3);
   await change('mode',55);
   await change('mode',57);
   await run();await completed('catch');
   assert.deepEqual(await phases(),['failure','success','success']);
   assert.equal(await js('document.querySelector(".effect-live-flow .effect-kaboom").textContent'),locale==='en'?'Out of Ammo!':'Sem munição!');
   assert.equal(await js('document.querySelector(".effect-live-flow .effect-node:last-child b").textContent'),'💬');
   await change('mode',58);await run();await completed('timeout');
   assert.deepEqual(await phases(),['timeout','timeout']);
   await change('mode',70);await run();await completed('scope');
   assert.equal(await js('document.querySelectorAll(".effect-finalizers b").length'),3);
   await change('mode',31);await change('operation2',3);await change('right2',0);
   assert.deepEqual(await outcome(),[-2,23,0,1,0,0]);await change('operation2',2);await change('right2',7);
   // Exercise each entry through its own controls, including previously gated plans.
   for(const group of ['outcome','cleanup','retry','deadline']){
     await select(group);
     const ids=await js('(()=>{'+openLibrary+'return Array.from(document.querySelectorAll(".effect-matches [data-kind='+group+']"),o=>Number(o.dataset.id))})()');
     for(const id of ids){
       await change('mode',id);
       if(group==='outcome'&&id===16)await change('duration',10);
       assert.equal(await js('document.querySelector("[data-effect-run]").disabled'),false,String(id));
       await run();
       await eventually(()=>js('!!document.querySelector(".effect-values,.effect-deadline,.effect-retry-table")'),'live method '+id);
       assert.equal(await js('!!document.querySelector(".effect-error")'),false,String(id));
       assert.ok(await js('document.documentElement.scrollWidth<=innerWidth+1'),'width '+width+' mode '+id);
     }
   }
   await select('outcome');
   await change('mode',22);await change('operation',3);await change('right',0);await run();
   await eventually(()=>js('!!document.querySelector(".effect-values")'),'three attempts');
   assert.equal((await outcome()).at(-1),3);
   await change('mode',37);await change('timeout',5);await run();
   await eventually(()=>js('document.querySelector("[data-effect-output]").dataset.resultKind==="timeout"'),'budget');
   await change('operation',0);await change('right',2);
   await change('mode',44);assert.match(await js('document.querySelector("[data-effect-code]").textContent'),/list\.at\(0\)/);
   await change('mode',47);assert.match(await js('document.querySelector("[data-effect-code]").textContent'),/batch\.value_at\(0\)/);
   assert.equal((await outcome())[1],23);
   await change('status',7);
   await change('mode',1);assert.equal(await js('document.querySelector("[data-effect-run]").disabled'),false);assert.deepEqual(await outcome(),[7,0,0,0]);
   await select('cleanup');assert.deepEqual(await outcome(),[7,0,-5,0]);
   await click('.effect-library input');assert.equal(await js('document.querySelectorAll(".effect-matches [data-kind=cleanup] > svg").length'),2);
   await click('.effect-matches [data-id="4"]');assert.match(await js('document.querySelector("[data-effect-code]").textContent'),/result = cleaned\n/);
   await change('mode',3);
   await change('status',0);assert.deepEqual(await outcome(),[0,10,-5,0]);await hearRun('failure');
   await change('status',7);
   await change('cleanup',0);assert.deepEqual(await outcome(),[7,0,-6,0]);
   await change('cleanupAgain',0);assert.deepEqual(await outcome(),[0,42,0,0]);
   await select('retry');
   assert.ok(await js('Array.from(document.querySelectorAll(".effect-picker-value, .effect-method")).filter(e=>e.offsetWidth).every(e=>e.scrollWidth<=e.clientWidth+1)'),'method names fit');
   assert.ok(await js('document.querySelector(".effect-library input").getBoundingClientRect().height < 54'),'picker uses one line');
   const badgeTone=async color=>{
     assert.equal(await js('getComputedStyle(document.querySelector(".effect-state-mark")).backgroundColor'),color);
     assert.equal(await js('getComputedStyle(document.querySelector("[data-effect-status]"),"::before").backgroundColor'),color);
   };
   await badgeTone('rgb(0, 134, 62)');
   const rows=await js('Array.from(document.querySelectorAll(".effect-retry-table tbody tr")).map(row=>row.lastElementChild.textContent)');
   assert.deepEqual(rows,['100 ms','200 ms','250 ms','250 ms','—']);
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-retry-table tbody tr")).animationName'),'effect-table-enter');
   await change('attempts',64);assert.equal(await js('getComputedStyle(document.querySelector(".effect-retry-table tbody tr:last-child")).animationDelay'),'0.238s');
   await change('attempts',0);
   assert.equal(await js('document.querySelectorAll(".effect-retry-table tbody tr").length'),1);
   await hearRun('failure');
   await select('deadline');await change('mode',62);assert.match(await js('document.querySelector("[data-effect-code]").textContent'),/println\(deadline\.remaining_ms\(\)\)/);await change('duration',800);const deadlineCueStart=await js('window.effectMedia.length');await click('[data-effect-run]');
   await badgeTone('rgb(49, 127, 255)');
   const first=await js('window.deadlineNode=document.querySelector(".effect-deadline");window.deadlineText=deadlineNode.querySelector("strong");window.deadlineProgress=deadlineNode.querySelector("progress");window.deadlineAnimation=deadlineNode.getAnimations()[0];Number(deadlineProgress.value)');
   await sleep(180);
   assert.ok(await js('window.deadlineNode===document.querySelector(".effect-deadline")&&window.deadlineText===deadlineNode.querySelector("strong")&&window.deadlineProgress===deadlineNode.querySelector("progress")&&window.deadlineAnimation===deadlineNode.getAnimations()[0]'));
   assert.ok(await js('Number(deadlineProgress.value)')<first);
   assert.equal(await js('window.effectMedia.length'),deadlineCueStart+1);
   await eventually(()=>js('window.effectMedia.length==='+String(deadlineCueStart+2)+'&&window.effectMedia.at(-1).played'),'deadline completion cue');
   assert.match(await js('window.effectPlayed.at(-1)'),/effect-ui-failure\.wav/);await sleep(100);assert.equal(await js('window.effectMedia.length'),deadlineCueStart+2);
   assert.equal(await js('document.querySelector("[data-effect-status]").dataset.state'),'expired');
   assert.equal(await js('document.querySelector(".effect-deadline .effect-result-badge").dataset.ok'),'false');
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-deadline .effect-state-mark")).animationName'),'effect-expired-settle');
   await badgeTone('rgb(249, 120, 0)');
   await change('duration',400);await click('[data-effect-run]');await select('outcome');const cancelledDeadlineCue=await js('window.effectMedia.length');await sleep(550);assert.equal(await js('window.effectMedia.length'),cancelledDeadlineCue);
   await select('deadline');await change('duration',120);await run();
   await eventually(()=>js('document.querySelector(".effect-deadline strong")?.textContent==="0 ms"'),'deadline elapsed');
   assert.match(await js('document.querySelector(".effect-deadline").textContent'),/expired: true/);
   assert.equal(await js('document.querySelector(".effect-deadline").style.getPropertyValue("--elapsed")'),'100%');
   assert.equal(await js('document.querySelector(".effect-ticks span:last-child").textContent'),'120 ms');
   await change('duration',-1);await run();
   assert.match(await js('document.querySelector(".effect-deadline").textContent'),/valid: false/);
   await hearRun('failure');
   await change('mode',1);
   await call('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'reduce'}]});await hearRun('failure');
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-result-enter")).animationName'),'none');
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-result-step")).opacity'),'1');
   assert.equal(await js('document.querySelector(".effect-result-enter").getAnimations().length'),0);
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-state-mark")).animationName'),'none');
   await call('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'no-preference'}]});
   const darkPaper=await js('getComputedStyle(document.documentElement).getPropertyValue("--paper")');
   await call('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'no-preference'},{name:'prefers-color-scheme',value:'light'}]});
   const lightPaper=await js('getComputedStyle(document.documentElement).getPropertyValue("--paper")');assert.notEqual(darkPaper,lightPaper);
   await change('mode',7);assert.equal(await js('document.querySelector("[data-effect-output]").dataset.resultKind'),'fatal');
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-state-mark")).color'),'rgb(255, 255, 255)');await js('document.querySelector("[data-effect-output]").scrollIntoView({block:"center"})');await sleep(350);await capture('effect-fatal-light');
   await change('mode',1);
   const layout=await js('(()=>{const root=document.querySelector("[data-effect-playground]"),r=root.getBoundingClientRect();return {page:document.documentElement.scrollWidth,width:innerWidth,left:r.left,right:r.right,lab:root.scrollWidth,client:root.clientWidth,selected:root.dataset.tab};})()');
   assert.ok(layout.page<=layout.width+1,JSON.stringify(layout));
   assert.ok(layout.left>=-1&&layout.right<=layout.width+1,JSON.stringify(layout));
   assert.ok(layout.lab<=layout.client+1,JSON.stringify(layout));
   assert.equal(layout.selected,'outcome');
   await select('cleanup');
   assert.equal(await js('document.querySelector("[data-effect-playground]").dataset.tab'),'cleanup');
   await select('outcome');
   for(const [kind,count] of [['rt',75],['fx',28]]){
    assert.equal(await js('(()=>{'+openLibrary+'return document.querySelectorAll(".effect-matches [data-kind='+kind+']").length})()'),count);
    await select(kind);
    assert.equal(await js('document.querySelectorAll(".effect-lesson").length'),1);
    assert.ok(await js('document.querySelector(".effect-lesson").dataset.lesson.startsWith('+JSON.stringify(kind+'.')+')'));
    await eventually(()=>js('!document.querySelector(".effect-companion").hidden'),'native examples');
    const palette=await js('new Set(Array.from(document.querySelectorAll(".effect-companion code[data-lang=mikasa] span"),n=>getComputedStyle(n).color)).size');
    assert.ok(palette>=4,'Mikasa example syntax colors');
   }
   await select('outcome');
   if(process.env.MIKASA_EFFECT_QA_SCREENSHOTS){
    const out=process.env.MIKASA_EFFECT_QA_SCREENSHOTS;await fs.mkdir(out,{recursive:true});
    await js('document.querySelector("[data-effect-playground]").scrollIntoView({block:"start"})');
    await sleep(100);
    const img=await call('Page.captureScreenshot',{format:'png'});
    await fs.writeFile(path.join(out,'effect-'+locale+'-'+width+'.png'),Buffer.from(img.data,'base64'));
    await js('(()=>{const b=document.querySelector(".effect-library input");b.scrollIntoView({block:"center"});b.focus({preventScroll:true});b.click()})()');
    await sleep(100);
    const picker=await call('Page.captureScreenshot',{format:'png'});await fs.writeFile(path.join(out,'effect-operations-'+locale+'-'+width+'.png'),Buffer.from(picker.data,'base64'));
    await press('Escape');
   }
   console.log(locale,width,'real WASM outcomes, cleanup, retry, deadline, all 130 methods and 103 native recipes in one picker, secondary icons, fatal cue, state motion, dark/light themes and layout OK');
  }
 }
 assert.deepEqual(exceptions.filter(x=>x.includes('effect-playground')),[]);
}finally{
 if(socket)socket.close();browser.kill();server.close();await sleep(100);try{await fs.rm(profile,{recursive:true,force:true,max_retries:3,retryDelay:100});}catch{}
}
