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
  res.writeHead(200,{'Content-Type':mime[path.extname(file)]||'application/octet-stream'});
  res.end(await fs.readFile(file));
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
 const select=key=>js('document.querySelector("[data-effect-tab='+key+']").click()');
 const change=(key,value)=>js('(()=>{const e=document.querySelector("[data-effect-field='+key+']");e.value='+JSON.stringify(String(value))+';e.dispatchEvent(new Event("change",{bubbles:true}));})()');
 const outcome=()=>js('Array.from(document.querySelectorAll(".effect-values dd")).map(n=>Number(n.textContent))');
 const run=()=>js('document.querySelector("[data-effect-run]").click()');
 await call('Runtime.enable');await call('Page.enable');
 await call('Page.addScriptToEvaluateOnNewDocument',{source:'window.effectPlayed=[];window.effectMedia=[];const realPlay=HTMLMediaElement.prototype.play;HTMLMediaElement.prototype.play=function(){const entry={src:this.src,volume:this.volume,played:false,ended:false};window.effectPlayed.push(this.src);window.effectMedia.push(entry);this.addEventListener("ended",()=>entry.ended=true,{once:true});const promise=realPlay.call(this);promise.then(()=>entry.played=true,()=>{});return promise;};'});
 for(const locale of ['en','pt-br']){
  for(const width of [1440,390,320]){
   await call('Emulation.setDeviceMetricsOverride',{width,height:width>800?950:820,deviceScaleFactor:1,mobile:width<800});
   await call('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'no-preference'}]});
   await call('Page.navigate',{url:base+(locale==='pt-br'?'pt-br/':'')+'native-effect/'});
   await eventually(()=>js('Boolean(document.querySelector("[data-effect-run]:not([disabled])") && document.querySelector(".effect-values"))'),'WASM '+locale+' '+width);
   assert.deepEqual(await outcome(),[0,42,0,0]);
   assert.equal(await js('window.effectPlayed.length'),0);
   await run();
   assert.equal(await js('window.effectPlayed.length'),0);
   const animations=await js('Array.from(document.querySelectorAll(".effect-values > div")).map(el=>({name:getComputedStyle(el).animationName,delay:getComputedStyle(el).animationDelay}))');
   assert.deepEqual(animations.map(x=>x.name),Array(4).fill('effect-card-enter'));
   assert.deepEqual(animations.map(x=>x.delay),['0.034s','0.068s','0.102s','0.136s']);
   assert.equal(await js('document.querySelector("[data-effect-output]").dataset.resultKind'),'success');
   assert.equal(await js('document.querySelector("[data-effect-status]").getAttribute("aria-live")'),'polite');
   assert.equal(await js('document.querySelector("[data-effect-sound]").getAttribute("aria-pressed")'),'true');
   assert.equal(await js('document.querySelector(".effect-picker-button").getAttribute("role")'),'combobox');
   await js('document.querySelector(".effect-picker-button").focus()');
   const press=async key=>{await call('Input.dispatchKeyEvent',{type:'keyDown',key,windowsVirtualKeyCode:({Enter:13,Escape:27,Home:36,ArrowDown:40})[key]});await call('Input.dispatchKeyEvent',{type:'keyUp',key,windowsVirtualKeyCode:({Enter:13,Escape:27,Home:36,ArrowDown:40})[key]});};
   await press('Enter');
   assert.equal(await js('document.querySelector(".effect-picker-button").getAttribute("aria-expanded")'),'true');
   assert.ok(await js('document.querySelectorAll(".effect-picker-option > svg").length')>=30);
   assert.equal(await js('document.querySelectorAll(".effect-picker-group").length'),6);
   assert.ok(await js('document.querySelector(".effect-picker-list").scrollHeight>document.querySelector(".effect-picker-list").clientHeight'));
   assert.ok(await js('document.documentElement.scrollWidth<=innerWidth+1'));
   for(const name of ['Effect::die','Effect::succeed','Effect::promise','Effect::sleep','Effect::sync','Effect::all','Effect::allPure','Effect::tryPromise','map','flatMap','orElse']){
     assert.ok(await js('Array.from(document.querySelectorAll(".effect-picker-option")).some(e=>e.textContent.startsWith('+JSON.stringify(name)+'))'),name);
   }
   await press('Home');await press('Escape');
   assert.equal(await js('document.querySelector(".effect-picker-button").getAttribute("aria-expanded")'),'false');
   assert.deepEqual(await outcome(),[0,42,0,0]);
   // Actual trusted keyboard event executes existing audio media; no generator.
   await press('Enter');await press('Home');for(let i=0;i<4;i++)await press('ArrowDown');await press('Enter');
   assert.deepEqual(await outcome(),[7,0,0,0]);
   assert.equal(await js('document.querySelector(".effect-picker-button").textContent'),'andThen');
   assert.match(await js('window.effectPlayed.at(-1)'),/effect-failure\.wav/);
   await eventually(()=>js('window.effectMedia.at(-1).played'),'trusted failure sample decoded');
   assert.equal(await js('window.effectMedia.at(-1).volume'),.78);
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
   assert.match(await js('window.effectPlayed.at(-1)'),/effect-click\.wav/);
   assert.equal(await js('window.effectMedia.at(-1).volume'),.72);
   const hearRun=async kind=>{
     const before=await js('window.effectMedia.length');await click('[data-effect-run]');
     await eventually(()=>js('window.effectMedia.length>='+String(before+2)+'&&window.effectMedia['+String(before+1)+'].played'),'run followed by '+kind);
     const cues=await js('window.effectMedia.slice('+String(before)+','+String(before+2)+')');
     assert.match(cues[0].src,/effect-run\.wav/);assert.equal(cues[0].volume,.74);assert.equal(cues[0].played,true);assert.equal(cues[0].ended,true);
     assert.match(cues[1].src,new RegExp('effect-'+kind+'\\.wav'));assert.equal(cues[1].volume,.78);
   };
   await hearRun('failure');
   await change('mode',2);await hearRun('success');
   // Constructors and expanded plans produce actual shared WASM results.
   await change('mode',7);assert.deepEqual(await outcome(),[7,0,0,7]);
   await change('mode',6);assert.deepEqual(await outcome(),[0,10,0,0]);
   await change('mode',2);await change('sourceKind',1);assert.deepEqual(await outcome(),[7,0,0,7]);
   await change('sourceKind',0);assert.deepEqual(await outcome(),[0,42,0,0]);
   await change('mode',14);assert.deepEqual(await outcome(),[0,23,0,0]);
   await change('operation',3);await change('right',0);assert.deepEqual(await outcome(),[-2,0,0,0]);
   await change('operation',0);await change('right',2);
   await change('mode',15);assert.deepEqual(await outcome(),[0,23,42,2,0,0]);
   assert.match(await js('document.querySelector("[data-effect-code]").textContent'),/Effect::allPure/);
   // The actual browser executes live host timers/Promises; UI remains
   // responsive and no synthetic or precomputed result is displayed.
   await click('.effect-picker-button');await click('.effect-picker-option[data-operation="16"]');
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
   await sleep(600);assert.equal(await js('document.querySelectorAll(".effect-values").length'),0);
   await change('mode',21);await change('duration',300);await change('timeout',20);await run();
   await eventually(()=>js('Boolean(document.querySelector(".effect-values"))'),'real timeout result');
   browserResult=await outcome();assert.deepEqual(browserResult.slice(0,4),[-8,0,0,0]);assert.ok(browserResult[4]>=20&&browserResult[4]<300);
   await change('mode',17);await change('status',-7);await change('timeout',1000);await run();
   await eventually(()=>js('Boolean(document.querySelector(".effect-values"))'),'real rejected promise');
   assert.deepEqual((await outcome()).slice(0,4),[-7,0,0,-7]);
   assert.match(await js('document.querySelector("[data-effect-code]").textContent'),/Promise::pending/);
   await change('mode',30);await run();await eventually(()=>js('Boolean(document.querySelector(".effect-values"))'),'real recoverable rejection');
   assert.deepEqual((await outcome()).slice(0,4),[-7,0,0,0]);
   await change('status',0);await change('timeout',0);await run();
   await eventually(()=>js('Boolean(document.querySelector(".effect-values"))'),'real resolved promise');
   assert.deepEqual((await outcome()).slice(0,4),[0,10,0,0]);
   await change('mode',18);assert.deepEqual(await outcome(),[0,23,42,2,0,0]);
   assert.match(await js('document.querySelector("[data-effect-code]").textContent'),/Effect::all\(list\)/);
   await change('mode',31);await change('operation2',3);await change('right2',0);
   assert.deepEqual(await outcome(),[-2,23,0,1,0,0]);await change('operation2',2);await change('right2',7);
   // Native-only execution remains clearly distinguished, not mocked.
   await change('mode',22);
   assert.equal(await js('document.querySelector("[data-effect-run]").disabled'),true);
   assert.equal(await js('document.querySelectorAll(".effect-values").length'),0);
   assert.match(await js('document.querySelector("[data-effect-output]").textContent'),/mikasa run --services main.mika/);
   await change('status',7);
   await change('mode',1);assert.equal(await js('document.querySelector("[data-effect-run]").disabled'),false);assert.deepEqual(await outcome(),[7,0,0,0]);
   await select('cleanup');assert.deepEqual(await outcome(),[7,0,-5,0]);
   await click('.effect-picker-button');assert.equal(await js('document.querySelectorAll(".effect-picker-option > svg").length'),2);
   await click('.effect-picker-option[data-operation="4"]');assert.match(await js('document.querySelector("[data-effect-code]").textContent'),/result = cleaned\n/);
   await change('mode',3);
   await change('status',0);assert.deepEqual(await outcome(),[0,10,-5,0]);await hearRun('failure');
   await change('status',7);
   await change('cleanup',0);assert.deepEqual(await outcome(),[7,0,-6,0]);
   await change('cleanupAgain',0);assert.deepEqual(await outcome(),[0,42,0,0]);
   await select('retry');
   const rows=await js('Array.from(document.querySelectorAll(".effect-retry-table tbody tr")).map(row=>row.lastElementChild.textContent)');
   assert.deepEqual(rows,['100 ms','200 ms','250 ms','250 ms','—']);
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-retry-table tbody tr")).animationName'),'effect-table-enter');
   await change('attempts',64);assert.equal(await js('getComputedStyle(document.querySelector(".effect-retry-table tbody tr:last-child")).animationDelay'),'0.238s');
   await change('attempts',0);
   assert.equal(await js('document.querySelectorAll(".effect-retry-table tbody tr").length'),1);
   await hearRun('failure');
   await select('deadline');await change('duration',800);const deadlineCueStart=await js('window.effectMedia.length');await click('[data-effect-run]');
   const first=await js('window.deadlineNode=document.querySelector(".effect-deadline");window.deadlineText=deadlineNode.querySelector("strong");window.deadlineProgress=deadlineNode.querySelector("progress");window.deadlineAnimation=deadlineNode.getAnimations()[0];Number(deadlineProgress.value)');
   await sleep(180);
   assert.ok(await js('window.deadlineNode===document.querySelector(".effect-deadline")&&window.deadlineText===deadlineNode.querySelector("strong")&&window.deadlineProgress===deadlineNode.querySelector("progress")&&window.deadlineAnimation===deadlineNode.getAnimations()[0]'));
   assert.ok(await js('Number(deadlineProgress.value)')<first);
   assert.equal(await js('window.effectMedia.length'),deadlineCueStart+1);
   await eventually(()=>js('window.effectMedia.length==='+String(deadlineCueStart+2)+'&&window.effectMedia.at(-1).played'),'deadline completion cue');
   assert.match(await js('window.effectPlayed.at(-1)'),/effect-success\.wav/);await sleep(100);assert.equal(await js('window.effectMedia.length'),deadlineCueStart+2);
   await change('duration',120);await run();
   await eventually(()=>js('document.querySelector(".effect-deadline strong")?.textContent==="0 ms"'),'deadline elapsed');
   assert.match(await js('document.querySelector(".effect-deadline").textContent'),/expired: true/);
   await change('duration',-1);await run();
   assert.match(await js('document.querySelector(".effect-deadline").textContent'),/valid: false/);
   await hearRun('failure');
   await select('outcome');
   await call('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'reduce'}]});await hearRun('failure');
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-result-enter")).animationName'),'none');
   assert.equal(await js('getComputedStyle(document.querySelector(".effect-result-step")).opacity'),'1');
   assert.equal(await js('document.querySelector(".effect-result-enter").getAnimations().length'),0);
   await call('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'no-preference'}]});
   const layout=await js('(()=>{const root=document.querySelector("[data-effect-playground]"),r=root.getBoundingClientRect();return {page:document.documentElement.scrollWidth,width:innerWidth,left:r.left,right:r.right,lab:root.scrollWidth,client:root.clientWidth,selected:document.querySelector("[data-effect-tab=outcome]").getAttribute("aria-selected")};})()');
   assert.ok(layout.page<=layout.width+1,JSON.stringify(layout));
   assert.ok(layout.left>=-1&&layout.right<=layout.width+1,JSON.stringify(layout));
   assert.ok(layout.lab<=layout.client+1,JSON.stringify(layout));
   assert.equal(layout.selected,'true');
   await js('document.querySelector("[data-effect-tab=outcome]").dispatchEvent(new KeyboardEvent("keydown",{key:"ArrowRight",bubbles:true}));');
   assert.equal(await js('document.querySelector("[data-effect-tab=cleanup]").getAttribute("aria-selected")'),'true');
   await select('outcome');
   if(process.env.MIKASA_EFFECT_QA_SCREENSHOTS){
    const out=process.env.MIKASA_EFFECT_QA_SCREENSHOTS;await fs.mkdir(out,{recursive:true});
    await js('document.querySelector("[data-effect-playground]").scrollIntoView({block:"start"})');
    await sleep(100);
    const img=await call('Page.captureScreenshot',{format:'png'});
    await fs.writeFile(path.join(out,'effect-'+locale+'-'+width+'.png'),Buffer.from(img.data,'base64'));
    await js('(()=>{const b=document.querySelector(".effect-picker-button");b.scrollIntoView({block:"center"});b.focus({preventScroll:true});b.click()})()');
    await sleep(100);
    const picker=await call('Page.captureScreenshot',{format:'png'});await fs.writeFile(path.join(out,'effect-operations-'+locale+'-'+width+'.png'),Buffer.from(picker.data,'base64'));
    await press('Escape');
   }
   console.log(locale,width,'real WASM outcomes, cleanup, retry, deadline, expanded grouped methods, native examples, keyboard, media and layout OK');
  }
 }
 assert.deepEqual(exceptions.filter(x=>x.includes('effect-playground')),[]);
}finally{
 if(socket)socket.close();browser.kill();server.close();await sleep(100);try{await fs.rm(profile,{recursive:true,force:true,maxRetries:3,retryDelay:100});}catch{}
}
