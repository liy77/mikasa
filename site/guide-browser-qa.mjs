// Optional real-browser regression: node site/guide-browser-qa.mjs BUILT_SITE
// Use MIKASA_BROWSER_BIN to select an installed Edge/Chromium executable.
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import os from 'node:os';
import http from 'node:http';
import {spawn} from 'node:child_process';
import {verifyJsRuntimeTabs} from './js-runtime-tabs-browser-check.mjs';
import {verifyUIKitReference} from './uikit-reference-browser-check.mjs';

if (!process.argv[2]) throw Error('Usage: node site/guide-browser-qa.mjs BUILT_SITE');
const root=path.resolve(process.argv[2]);
const mime={'.html':'text/html; charset=utf-8','.css':'text/css','.js':'text/javascript',
 '.json':'application/json','.wasm':'application/wasm','.svg':'image/svg+xml',
 '.woff2':'font/woff2','.png':'image/png','.webp':'image/webp'};
const server=http.createServer(async(req,res)=>{
 try {
  const pathname=new URL(req.url,'http://localhost').pathname;
  if(!pathname.startsWith('/mikasa/'))throw Error('outside project');
  let file=path.resolve(root,decodeURIComponent(pathname.slice(8)));
  if(file!==root&&!file.startsWith(root+path.sep))throw Error('outside root');
  if((await fs.stat(file)).isDirectory())file=path.join(file,'index.html');
  res.writeHead(200,{'Content-Type':mime[path.extname(file)]||'application/octet-stream'});
  res.end(await fs.readFile(file));
 }catch{res.writeHead(404);res.end();}
});
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
const base='http://127.0.0.1:'+server.address().port+'/mikasa/docs/';
const profile=await fs.mkdtemp(path.join(os.tmpdir(),'mikasa-guide-qa-'));
const executable=process.env.MIKASA_BROWSER_BIN||(process.platform==='win32'
 ?'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe':'chromium');
const browser=spawn(executable,['--headless=new','--disable-gpu','--no-first-run',
 '--no-default-browser-check','--remote-debugging-port=0','--user-data-dir='+profile,'about:blank'],
 {stdio:'ignore',windowsHide:true});
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
const eventually=async(fn,label)=>{
 for(let i=0;i<160;i++){try{const value=await fn();if(value)return value;}catch{}await sleep(50);}
 throw Error('timeout '+label);
};
let socket;
try {
 const port=await eventually(async()=>Number((await fs.readFile(path.join(profile,'DevToolsActivePort'),'utf8')).split('\n')[0]),'devtools');
 const page=(await (await fetch('http://127.0.0.1:'+port+'/json/list')).json()).find(x=>x.type==='page');
 socket=new WebSocket(page.webSocketDebuggerUrl);
 await new Promise((resolve,reject)=>{socket.addEventListener('open',resolve,{once:true});socket.addEventListener('error',reject,{once:true});});
 let id=0;
 const pending=new Map();
 socket.addEventListener('message',event=>{const x=JSON.parse(event.data);if(pending.has(x.id)){
  const [resolve,reject]=pending.get(x.id);pending.delete(x.id);x.error?reject(x.error):resolve(x.result);
 }});
 const call=(method,params={})=>new Promise((resolve,reject)=>{
  const i=++id;pending.set(i,[resolve,reject]);socket.send(JSON.stringify({id:i,method,params}));
 });
 const js=async expression=>{
  const out=await call('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});
  if(out.exceptionDetails)throw Error(out.exceptionDetails.exception?.description||out.exceptionDetails.text);
  return out.result.value;
 };
 await call('Page.enable');
 const ready=()=>js('document.readyState==="complete" && !!document.querySelector(".site-header .guide-search input") && !document.querySelector(".guide-search").hidden');
 const navigate=async url=>{await call('Page.navigate',{url});await eventually(async()=>await js('location.href')===url&&await ready(),'page '+url);};
 const metrics=(width,height,mobile)=>call('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile});
 const key=async(key,code,vk)=>{
  await call('Input.dispatchKeyEvent',{type:'keyDown',key,code,text:key==='/'?'/':'',windowsVirtualKeyCode:vk});
  await call('Input.dispatchKeyEvent',{type:'keyUp',key,code,windowsVirtualKeyCode:vk});
 };
 const measure=()=>js('(()=>{const r=document.querySelector(".guide-search input").getBoundingClientRect();return {top:r.top,bottom:r.bottom,left:r.left,right:r.right,width:innerWidth,height:innerHeight,docWidth:document.documentElement.scrollWidth,headerBottom:document.querySelector(".site-header").getBoundingClientRect().bottom}})()');
 const visible=async(label)=>{
  const m=await measure();assert.ok(m.top>=0&&m.bottom<=m.height,label+' search visible');
  assert.ok(m.left>=0&&m.right<=m.width&&m.docWidth<=m.width,label+' no horizontal page overflow');
  assert.ok(m.bottom<=m.headerBottom+1,label+' field within sticky header');
 };
 const compactControls=async(mobile)=>{
  const sizes=await js(`(()=>{
   const field=document.querySelector('.guide-search input'), toggle=document.querySelector('.theme-toggle'), key=document.querySelector('.guide-search kbd');
   const bounds=e=>{const r=e.getBoundingClientRect();return {h:r.height,w:r.width,y:r.top+r.height/2,radius:parseFloat(getComputedStyle(e).borderTopLeftRadius)}};
   return {field:bounds(field),toggle:bounds(toggle),key:bounds(key),keyVisible:getComputedStyle(key).display!=='none',theme:toggle.getAttribute('aria-label')};
  })()`);
  assert.ok(sizes.field.h>=34&&sizes.field.h<=(mobile?42:38),'compact but usable search');
  assert.ok(sizes.toggle.h>=34&&sizes.toggle.h<=42,'compact but usable theme');
  assert.ok(sizes.field.radius>=sizes.field.h/2&&sizes.toggle.radius>=sizes.toggle.h/2,'pill-shaped search and theme');
  assert.ok(sizes.theme,'theme has an accessible label');
  if(!mobile){
   assert.ok(Math.abs(sizes.field.y-sizes.toggle.y)<=1,'desktop controls vertically aligned');
   assert.ok(sizes.keyVisible&&Math.abs(sizes.key.y-sizes.field.y)<=1,'shortcut badge centered');
  }else assert.ok(!sizes.keyVisible,'mobile omits desktop keyboard badge');
  console.log('Compact controls:',mobile?'mobile':'desktop',JSON.stringify(sizes));
 };
 const appearance=async(light)=>{
  const state=await js(`(()=>{const css=getComputedStyle(document.documentElement),brand=document.querySelector('.brand img');return {paper:css.getPropertyValue('--paper').trim(),surface:css.getPropertyValue('--surface').trim(),filter:getComputedStyle(brand).filter,theme:document.documentElement.dataset.theme||'system'}})()`);
  if(light){
   assert.equal(state.paper,'#e8e3db','soft light page color');
   assert.equal(state.surface,'#f1ece4','soft light surfaces');
   assert.match(state.filter,/drop-shadow\(/,'white bird has contour');
   if(process.env.MIKASA_GUIDE_QA_LIGHT_SCREENSHOT){
    const shot=await call('Page.captureScreenshot',{format:'png'});
    await fs.writeFile(process.env.MIKASA_GUIDE_QA_LIGHT_SCREENSHOT,Buffer.from(shot.data,'base64'));
   }
  }else{
   assert.equal(state.paper,'#0b0b10','dark background unchanged');
   assert.equal(state.filter,'none','dark bird unchanged');
  }
  console.log('Appearance:',JSON.stringify(state));
 };
 const scrollList=()=>js('(()=>{const b=document.querySelector(".guide-body"),a=[...document.querySelectorAll(".docs-guide-list a")];const link=a[Math.min(70,a.length-6)];b.scrollTop+=link.getBoundingClientRect().top-b.getBoundingClientRect().top-110;return {top:b.scrollTop,path:link.href}})()');
 const currentList=()=>js('document.querySelector(".guide-body").scrollTop');
 const clickLink=href=>js('([...document.querySelectorAll(".docs-guide-list a")].find(a=>a.href==='+JSON.stringify(href)+')).click()');
 const checkList=async(expected,label)=>{await eventually(async()=>Math.abs(await currentList()-expected)<=3,label);};
 const searchResults=()=>js('!document.querySelector(".guide-search-results")?.hidden && [...document.querySelectorAll(".guide-search-results a")].length>0');
 const search=async text=>{
  await slash();await call('Input.insertText',{text});
  await eventually(searchResults,'full content results: '+text);
 };
 const slash=async()=>{
  await js('document.activeElement.blur()');await key('/','Slash',191);
  await eventually(()=>js('document.activeElement===document.querySelector(".guide-search input") && document.querySelector(".guide-disclosure").open'),'slash focus');
 };

 // Desktop: field is visible at both ends of the article; scrolling the
 // category column, navigating, reloading and clearing search keep its place.
 await call('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:'light'}]});
 // The shared MUI guide shell exposes a single, responsive reading index.
 // A wide desktop relocates it to a sticky rail; resizing to phone returns
 // the same element to the article without replacing links or losing anchors.
 await metrics(1440,900,false);await navigate(base+'pt-br/language/');
 await eventually(()=>js('document.querySelector(".docs-layout > .page-toc")?.open'), 'wide reading index');
 assert.equal(await js('document.querySelectorAll(".page-toc").length'),1);
 await js('window.readingIndex=document.querySelector(".page-toc");window.readingIndex.querySelector("a").click()');
 await eventually(()=>js('!!document.querySelector(".page-toc a[aria-current=location]")'),'reading index highlights visible heading');
 assert.ok(await js('(()=>{const article=document.querySelector(".prose").getBoundingClientRect(),toc=document.querySelector(".page-toc").getBoundingClientRect();return toc.left>=article.right-1&&document.documentElement.scrollWidth<=innerWidth+1})()'));
 if(process.env.MIKASA_READING_DESKTOP_SCREENSHOT){
   await js('window.scrollTo(0,0)');
   const shot=await call('Page.captureScreenshot',{format:'png'});await fs.writeFile(process.env.MIKASA_READING_DESKTOP_SCREENSHOT,Buffer.from(shot.data,'base64'));
 }
 await metrics(390,844,true);
 await eventually(()=>js('window.readingIndex===document.querySelector(".prose > .page-toc")&&!readingIndex.open'),'same index restored inline');
 assert.ok(await js('document.documentElement.scrollWidth<=innerWidth+1'));
 if(process.env.MIKASA_READING_MOBILE_SCREENSHOT){
   await js('window.scrollTo(0,0)');
   const shot=await call('Page.captureScreenshot',{format:'png'});await fs.writeFile(process.env.MIKASA_READING_MOBILE_SCREENSHOT,Buffer.from(shot.data,'base64'));
 }
 await metrics(1440,900,false);await navigate(base+'pt-br/library-index/');
 await compactControls(false);
 await appearance(true);
 const initialTheme=await js('document.querySelector(".theme-toggle").getAttribute("aria-label")');
 await js('document.querySelector(".theme-toggle").click()');
 await eventually(()=>js('document.querySelector(".theme-toggle").getAttribute("aria-label")!=='+JSON.stringify(initialTheme)),'theme cycles');
 await compactControls(false);
 await appearance(false);
 const next=await js('document.querySelector(".theme-toggle").getAttribute("aria-label")');
 await js('document.querySelector(".theme-toggle").click()');
 await eventually(()=>js('document.querySelector(".theme-toggle").getAttribute("aria-label")!=='+JSON.stringify(next)),'theme cycles again');
 await compactControls(false);
 await appearance(true);
 if(process.env.MIKASA_GUIDE_QA_SCREENSHOT){
  const image=await call('Page.captureScreenshot',{format:'png'});
  await fs.writeFile(process.env.MIKASA_GUIDE_QA_SCREENSHOT,Buffer.from(image.data,'base64'));
 }
 await visible('desktop top');await js('window.scrollTo(0,document.documentElement.scrollHeight)');
 await visible('desktop bottom');
 let position=await scrollList();assert.ok(position.top>1000,'desktop reaches deep library section');
 await clickLink(position.path);await eventually(()=>js('location.href==='+JSON.stringify(position.path)+' && document.readyState==="complete" && !!document.querySelector(".site-header .guide-search")'),'desktop link');
 await checkList(position.top,'desktop restore');await visible('desktop destination');
 const origin=await js('performance.timeOrigin');await call('Page.reload');
 await eventually(async()=>await js('performance.timeOrigin')!==origin&&await ready(),'reload');
 await checkList(position.top,'reload restore');
 assert.equal(await js('performance.getEntriesByType("resource").filter(e=>/guide-search-.*\\.json/.test(e.name)).length'),0,'search corpus is lazy');
 await search('monotonico');
 assert.ok(await js('[...document.querySelectorAll(".guide-result-snippet mark")].some(m=>m.textContent.normalize("NFD").replace(/[\\u0300-\\u036f]/g,"").toLowerCase().startsWith("monotonico"))'),'unaccented body query highlights accented source excerpt');
 assert.ok(await js('[...document.querySelectorAll(".guide-search-results a")].some(a=>a.hash&&a.textContent.toLowerCase().includes("monot"))'),'real section anchors');
 await visible('body search desktop');
 await search('auto');
 assert.ok(await js('[...document.querySelectorAll(".guide-result mark")].some(m=>m.textContent.toLowerCase()==="auto")'),'exact code term highlighted');
 assert.equal(await js('performance.getEntriesByType("resource").filter(e=>/guide-search-.*\\.json/.test(e.name)).length'),1,'one corpus request per locale page');
 await slash();await call('Input.insertText',{text:'phantom'});
 await eventually(()=>js('!document.querySelector(".guide-search-results").hidden'),'phantom indexed search');
 const phantomIndexed=await js('(async()=>{const u=document.querySelector(\'meta[name="mikasa-doc-search"]\').content;const index=await fetch(u).then(r=>r.json());return index.sections.some(x=>/\\bphantom\\b/i.test(x[2]+" "+x[3]));})()');
 if(phantomIndexed)assert.ok(await js('[...document.querySelectorAll(".guide-result mark")].some(m=>m.textContent.toLowerCase()==="phantom")'),'phantom exact body/code/section');
 else assert.equal(await js('document.querySelectorAll(".guide-search-results a").length'),0,'no fabricated phantom results before docs exist');
 await search('QUIC');
 if(process.env.MIKASA_SEARCH_QA_SCREENSHOT){const shot=await call('Page.captureScreenshot',{format:'png'});await fs.writeFile(process.env.MIKASA_SEARCH_QA_SCREENSHOT,Buffer.from(shot.data,'base64'));}
 await js('document.querySelector(".guide-search button").click()');
 await checkList(position.top,'search clear restored');
 await navigate(base+'library-index/');assert.equal(await currentList(),0,'locale independent');

 // Mobile: search never disappears into the disclosure, even deep in an
 // article. The disclosure closes on navigation, then resumes its list.
 await metrics(390,844,true);await navigate(base+'pt-br/library-index/');
 await compactControls(true);
 assert.ok(await js('!document.querySelector(".guide-disclosure").open'));
 await visible('mobile closed');await js('window.scrollTo(0,document.documentElement.scrollHeight)');
 await visible('mobile bottom');await js('window.scrollTo(0,0);document.querySelector(".guide-summary").click()');
 await eventually(()=>js('document.querySelector(".guide-disclosure").open'),'mobile open');
 position=await scrollList();assert.ok(position.top>1000,'mobile reaches deep library section');
 await clickLink(position.path);await eventually(()=>js('location.href==='+JSON.stringify(position.path)+' && document.readyState==="complete" && !!document.querySelector(".site-header .guide-search")'),'mobile link');
 assert.ok(await js('!document.querySelector(".guide-disclosure").open'));
 await visible('mobile destination');await js('document.querySelector(".guide-summary").click()');
 await checkList(position.top,'mobile reopen restore');
 await search('QUIC');
 await visible('mobile full content results');
 if(process.env.MIKASA_SEARCH_QA_MOBILE_SCREENSHOT){const shot=await call('Page.captureScreenshot',{format:'png'});await fs.writeFile(process.env.MIKASA_SEARCH_QA_MOBILE_SCREENSHOT,Buffer.from(shot.data,'base64'));}
 assert.ok(await js('[...document.querySelectorAll(".guide-search-results a")].every(a=>a.scrollWidth<=a.clientWidth+1)'),'mobile result cards fit');
 const result=await js('document.querySelector(".guide-search-results a").href');
 await key('Enter','Enter',13);
 await eventually(()=>js('location.href==='+JSON.stringify(result)+' && document.readyState==="complete" && !!document.querySelector(".site-header .guide-search")'),'mobile search result');
 assert.ok(await js('!location.hash || !!document.getElementById(decodeURIComponent(location.hash.slice(1)))'),'section destination exists');
 assert.ok(await js('!document.querySelector(".guide-disclosure").open'));
 await js('document.querySelector(".guide-summary").click()');
 await eventually(()=>js('(()=>{const a=document.querySelector(".docs-guide-list a[aria-current]"),b=document.querySelector(".guide-body");return a&&a.getBoundingClientRect().top>=b.getBoundingClientRect().top-2&&a.getBoundingClientRect().bottom<=b.getBoundingClientRect().bottom+2})()'),'searched guide is visible in full list');

 // Narrow phone / short viewport: open panel stays within the usable screen.
 await metrics(320,568,true);await navigate(base+'pt-br/library-index/');await visible('320 collapsed');
 await compactControls(true);
 await slash();await eventually(()=>js('document.querySelector(".guide-body").getBoundingClientRect().bottom<=innerHeight+1'),'320 open panel fits');
 await visible('320 expanded');

 // Benchmarks animate measured bars on first view and keep icons legible in
 // either theme. Reduced motion must show the same static values immediately.
 await metrics(1440,900,false);
 await call('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:'light'},{name:'prefers-reduced-motion',value:'no-preference'}]});
 await navigate(base+'pt-br/benchmarks/');
 await js('document.querySelector(".cli-bench-card").scrollIntoView({block:"center"})');
 await eventually(()=>js('document.querySelector(".cli-bench-card").hasAttribute("data-animated")'),'benchmark becomes visible');
 const bench=await js('(()=>{const card=document.querySelector(".cli-bench-card"),marks=[...card.querySelectorAll(".benchmark-mark")],bar=card.querySelector(".cli-bench-track i");return {marks:marks.map(m=>({type:m.className,mask:getComputedStyle(m).maskImage})),animation:getComputedStyle(bar).animationName,old:card.textContent.includes("Mikasa anterior"),blood:[...document.querySelectorAll(".results th")].some(th=>th.textContent.includes("Blood"))}})()');
 assert.ok(bench.marks.length===3&&bench.marks.every(mark=>mark.mask!=='none'),'real monochrome marks in JSON comparison');
 assert.equal(bench.animation,'cli-benchmark-grow');assert.ok(!bench.old&&bench.blood,'new labels and Blood table');
 await sleep(950);
 if(process.env.MIKASA_BENCHMARK_QA_SCREENSHOT){
  const shot=await call('Page.captureScreenshot',{format:'png'});await fs.writeFile(process.env.MIKASA_BENCHMARK_QA_SCREENSHOT,Buffer.from(shot.data,'base64'));
 }
 const four=await js('(()=>{const tables=[...document.querySelectorAll(".four-compiler-table")],mark=tables[0]?.querySelector(".mark-c");return {rows:tables.map(t=>t.tBodies[0].rows.length),blood:tables.every(t=>t.querySelector(".mark-blood")),c:mark&&getComputedStyle(mark).maskImage,unmeasured:tables.some(t=>t.querySelector(".bench-unmeasured"))}})()');
 assert.deepEqual(four.rows,[7,6],'all compile and runtime rows in new matched receipt');
 assert.ok(four.blood&&four.c.includes('c-mark.svg')&&!four.unmeasured,'four genuine compiler columns and C logo');
 if(process.env.MIKASA_COMPILER_QA_SCREENSHOT){
  await js('document.querySelector(".four-compiler-table").scrollIntoView({block:"center"})');await sleep(200);
  const shot=await call('Page.captureScreenshot',{format:'png'});await fs.writeFile(process.env.MIKASA_COMPILER_QA_SCREENSHOT,Buffer.from(shot.data,'base64'));
 }
 await call('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:'light'},{name:'prefers-reduced-motion',value:'reduce'}]});
 const beforeReload=await js('performance.timeOrigin');await call('Page.reload');await eventually(async()=>await js('performance.timeOrigin')!==beforeReload&&await ready(),'reduced motion reload');
 await js('document.querySelector(".cli-bench-card").scrollIntoView({block:"center"})');await sleep(250);
 assert.ok(await js('!document.querySelector(".cli-bench-card").hasAttribute("data-animated")&&getComputedStyle(document.querySelector(".cli-bench-track i")).animationName==="none"'),'reduced motion leaves chart static');
 await metrics(390,844,true);await visible('benchmark mobile');
 const benchDir=new URL('../docs/benchmarks/',import.meta.url);
 const libraryData=JSON.parse(await fs.readFile(new URL('library-recorded.json',benchDir),'utf8'));
 const historyData=JSON.parse(await fs.readFile(new URL('toolchain-recorded.json',benchDir),'utf8'));
 const variantsData=JSON.parse(await fs.readFile(new URL('grep-variants.json',benchDir),'utf8'));
 const receiptNames=(await fs.readdir(benchDir,{withFileTypes:true})).filter(e=>e.isFile()).map(e=>e.name).sort();
 const dashboard=async()=>{
  const d=await js('(()=>{const q=s=>[...document.querySelectorAll(s)],ids=q("[id]").map(x=>x.id);return {libraries:q("[data-benchmark-dashboard-libraries] [data-recorded-benchmark]").map(x=>x.dataset.recordedBenchmark).sort(),libCards:q("[data-benchmark-dashboard-libraries] [data-benchmark-workload]").length,history:q("[data-toolchain-group]").length,variants:q("[data-grep-verification] table")[1]?.tBodies[0].rows.length,experiments:q("[data-benchmark-dashboard-experiments] tbody tr").length,archive:q("[data-benchmark-receipt]").map(x=>x.dataset.benchmarkReceipt).sort(),anchors:["cli-tools","compact-grep","historical-grep-profiles","paired-full-profiles","buffer-kernel","library-benchmarks","profile-experiments","historical-toolchain","benchmark-archive"].every(id=>document.getElementById(id)&&document.querySelector(".docs-toc a[href=\\\"#"+id+"\\\"]")),unique:ids.length===new Set(ids).size,fit:document.documentElement.scrollWidth<=innerWidth+1}})()');
  assert.deepEqual(d.libraries,Object.keys(libraryData.libraries).sort());assert.equal(d.libCards,Object.values(libraryData.libraries).reduce((n,l)=>n+l.cards.length,0));
  assert.equal(d.history,historyData.groups.length);assert.equal(d.variants,variantsData.workloads.length);assert.equal(d.experiments,0);
  assert.deepEqual(d.archive,receiptNames);assert.ok(d.anchors&&d.unique&&d.fit,'dashboard anchors, unique IDs and viewport fit');
 };
 await dashboard();await metrics(320,568,true);await dashboard();
 await metrics(1440,900,false);await navigate(base+'benchmarks/');await dashboard();
 await metrics(390,844,true);await dashboard();
 const pairData=JSON.parse(await fs.readFile(new URL('grep-paired-73a72e6-first.json',benchDir),'utf8'));
 const pairMasks=role=>pairData.workloads.map(w=>{const t=[role,'bgrep','ripgrep'].map(k=>w.results[k].median_ms);return t.map(v=>v===Math.min(...t));});
 const fullPair=async()=>{const state=await js('(()=>{const p=document.querySelector("[data-full-grep-profiles]"),h=document.querySelector("[data-grep-history]"),c=document.querySelector("#compact-grep");return {pair:!!p&&!p.open&&p.querySelectorAll("[data-paired-profile]").length===2,history:!!h&&!h.open,compact:[...c.querySelectorAll("tbody")].map(b=>[...b.rows].map(r=>r.cells.length===4&&r.cells[1].classList.contains("bench-fastest")))}})()');assert.ok(state.pair&&state.history,'full profiles and historical profiles are separate closed disclosures');assert.equal(state.compact.length,2);assert.ok(state.compact.every(rows=>rows.length===13&&rows.every(Boolean)),'current compact 13/13 medians in both rounds');await js('document.querySelector("[data-full-grep-profiles]").open=true');for(const [profile,role] of [['standalone','mikasa'],['sdk','baseline_mikasa']]){const got=await js('(()=>{const p=document.querySelector("#paired-grep-current [data-paired-profile='+profile+']");return [...p.querySelectorAll("tbody tr")].map(r=>[...r.querySelectorAll("td")].map(c=>c.classList.contains("bench-fastest")))})()');assert.deepEqual(got,pairMasks(role),'full '+profile+' uses actual measured minima and three competitors');}assert.ok(await js('document.documentElement.scrollWidth<=innerWidth+1'),'expanded full profiles fit viewport');assert.ok(await js('!!document.querySelector("#paired-grep-current [data-static-ordinary]")&&!document.querySelector("#paired-grep-current [data-static-ordinary]").open'),'static ordinary study stays separately collapsed');await js('document.querySelector("[data-full-grep-profiles]").open=false');};
 await fullPair();
 console.log('Complete benchmark dashboard: EN/PT-BR, all library cards, 13 grep cases, experiment references, historical groups, full receipt archive, responsive.');

 // Each measured utility uses the same verified receipt, with only its own workloads.
 await metrics(1440,900,false);await navigate(base+'pt-br/lib-jq/');
 const jq=await js('(()=>{const s=document.querySelector("[data-library-benchmark=lib-jq]");return {state:s?.dataset.benchmarkState,rows:[...s.querySelectorAll("[data-benchmark-workload]")].map(c=>c.dataset.benchmarkWorkload),marks:s.querySelectorAll(".mark-jq").length}})()');
 assert.deepEqual(jq.rows,['json-project','json-select']);assert.equal(jq.state,'measured');assert.equal(jq.marks,2);
 await navigate(base+'pt-br/lib-grep/');
 await fullPair();
 await js('document.querySelector("[data-grep-history]").open=true');
 assert.ok(await js('(()=>{const captions=[...document.querySelectorAll("[data-grep-verification] caption")];return captions.length===2&&captions.every(c=>{const style=getComputedStyle(c);return parseFloat(style.paddingLeft)>=12&&parseFloat(style.paddingRight)>=12&&parseFloat(style.paddingTop)>=10})})()'),'verification table captions have real inset from rounded edges');
 const cliReceipt=JSON.parse(await fs.readFile(new URL('../docs/benchmarks/cli-tools.json',import.meta.url),'utf8'));
 const hybrid=!!cliReceipt.methodology.mikasa_grep_parallelism?.sequential_block_bytes;
 const repeat=JSON.parse(await fs.readFile(new URL('../docs/benchmarks/'+(hybrid?'grep-confirmation.json':'grep-adaptive-confirmation.json'),import.meta.url),'utf8'));
 const variants=JSON.parse(await fs.readFile(new URL('../docs/benchmarks/'+(hybrid?'grep-variants.json':'grep-adaptive-variants.json'),import.meta.url),'utf8'));
 const standardResults=r=>{const w=r.workloads.find(x=>x.id==='literal-search');return Object.fromEntries([...w.results,w.baseline_mikasa].map(x=>[x.tool,x]));};
 const toolOrder=['mikasa','bgrep','ripgrep'];
 const winnerMask=results=>{const times=toolOrder.map(tool=>results[tool].median_ms),min=Math.min(...times);return times.map(t=>t===min);};
 const expectedMasks=[[standardResults(cliReceipt),standardResults(repeat)].map(winnerMask),variants.workloads.map(w=>winnerMask(w.results))];
 const actualMasks=await js('(()=>{const v=document.querySelector("[data-grep-verification]");return [...v.querySelectorAll(".grep-verification-table")].map(t=>[...t.tBodies[0].rows].map(r=>[...r.querySelectorAll("td")].map(c=>c.classList.contains("bench-fastest"))))})()');
 assert.deepEqual(actualMasks,expectedMasks,'every repeat and variant highlights the measured minimum, regardless of brand');
 assert.ok(await js('!!document.querySelector("[data-frontend-sdk-scout]")&&!!document.querySelector("[data-frontend-sdk-initial-benchmark]")'),'earlier SDK evidence remains available in historical disclosure');
 await js('document.querySelector("[data-grep-history]").open=false');
 if(process.env.MIKASA_LIBRARY_BENCH_QA_SCREENSHOT){await js('document.querySelector("[data-library-benchmark=lib-grep]").scrollIntoView({block:"center"})');await sleep(800);const shot=await call('Page.captureScreenshot',{format:'png'});await fs.writeFile(process.env.MIKASA_LIBRARY_BENCH_QA_SCREENSHOT,Buffer.from(shot.data,'base64'));}
 await navigate(base+'pt-br/lib-awk/');assert.ok(await js('getComputedStyle(document.querySelector("[data-library-benchmark=lib-awk] .mark-gnu")).maskImage.includes("gnu-mark.svg")'),'GNU Awk uses GNU head mark');
 await navigate(base+'pt-br/zlib-fast/');assert.equal(await js('document.querySelectorAll("[data-library-benchmark=zlib-fast] [data-benchmark-workload]").length'),libraryData.libraries["zlib-fast"].cards.length);assert.ok(await js('document.querySelector("[data-library-benchmark=zlib-fast] .is-output-winner")!==null'),'compression size is a distinct metric');
 await metrics(390,844,true);await visible('library benchmark mobile');

 // The actual Image playground must invoke its native WASM, not a CSS filter.
 await metrics(1440,900,false);await navigate(base+'pt-br/native-image/');
 await eventually(()=>js('document.querySelector("[data-image-playground]")?.dataset.ready==="true"'),'native WASM image engine and sample ready');
 const original=await js('(()=>{const c=document.querySelector("[data-image-original]");return {w:c.width,h:c.height}})()');
 assert.ok(original.w>1&&original.h>1,'sample image has real dimensions');
 const imageHash=()=>js('(()=>{const c=document.querySelector("[data-image-canvas]"),a=c.getContext("2d").getImageData(0,0,c.width,c.height).data;let h=2166136261;for(let i=0;i<a.length;i++)h=Math.imul(h^a[i],16777619);return [c.width,c.height,h>>>0]})()');
 const originalHash=await imageHash();
 const choose=async method=>{await js('document.querySelector("[data-image-picker-button]").click();document.querySelector("[data-image-picker-list] [data-method='+method+']").click()');await eventually(()=>js('document.querySelector("[data-image-status]").textContent.includes("'+method+' executado")'),'live '+method);};
 const radius=async value=>{await js('(()=>{const control=document.querySelector("[name=radius]");control.value="'+value+'";control.dispatchEvent(new Event("input",{bubbles:true}))})()');await sleep(100);};
 const step=()=>js('Number(document.querySelector("[data-image-playground]").dataset.history)');
 await js('document.querySelector("[data-image-playground]").scrollIntoView({block:"start"});document.querySelector("[data-image-picker-button]").click()');
 assert.ok(await js('(()=>{const m=document.querySelector("[data-image-picker-list]"),b=[...m.querySelectorAll("[role=option]")];return b.length===document.querySelector("[data-image-method]").options.length&&b.every(x=>x.querySelector("svg path,svg circle,svg rect"))&&m.querySelector("[data-method=blur] svg circle")!==null&&!m.hidden})()'),'all method choices have graphical icons');
 await js('document.querySelector("[data-method=grayscale]").click()');
 await eventually(()=>js('document.querySelector("[data-image-status]").textContent.includes("grayscale executado")'),'real grayscale operation without Run');
 assert.ok(await js('document.querySelector("[data-image-run]").hidden&&!document.querySelector("[data-image-live]").hidden'),'live effects do not require a run click');
 assert.ok(await js('(()=>{const c=document.querySelector("[data-image-canvas]"),p=c.getContext("2d").getImageData(0,0,c.width,c.height).data;let visible=0;for(let n=0;n<p.length;n+=4){if(p[n+3]>0){visible++;if(Math.abs(p[n]-p[n+1])>1||Math.abs(p[n+1]-p[n+2])>1)return false}}return visible>0})()'),'all actual visible pixels are grayscale');
 const grayHash=await imageHash();assert.notDeepEqual(grayHash,originalHash);
 await choose('rotate90');const rotated=await imageHash();assert.deepEqual(rotated.slice(0,2),[original.h,original.w]);
 await js('document.querySelector("[data-image-undo]").click()');assert.deepEqual(await imageHash(),grayHash,'undo restores exact preceding pixels');
 await js('document.querySelector("[data-image-redo]").click()');assert.deepEqual(await imageHash(),rotated,'redo restores exact pixels');
 await js('document.querySelector("[data-image-reset]").click()');assert.deepEqual(await imageHash(),originalHash,'restore original pixels');
 await js('document.querySelector("[data-image-undo]").click()');assert.deepEqual(await imageHash(),rotated,'restore is also undoable');
 await js('document.querySelector("[data-image-redo]").click()');assert.deepEqual(await imageHash(),originalHash);
 await choose('blur');const blur5=await imageHash(),historyLength=await step();assert.notDeepEqual(blur5,originalHash);
 await radius(0);assert.deepEqual(await imageHash(),originalHash,'zero radius reads the unchanged base instead of blurring cumulatively');
 await radius(12);const blur12=await imageHash();assert.notDeepEqual(blur12,blur5);
 await radius(5);assert.deepEqual(await imageHash(),blur5,'same slider value gives identical pixels');assert.equal(await step(),historyLength,'slider input coalesces into one undoable edit');
 await js('document.querySelector("[data-image-undo]").click()');assert.deepEqual(await imageHash(),originalHash);await js('document.querySelector("[data-image-redo]").click()');assert.deepEqual(await imageHash(),blur5);
 await js('document.querySelector("[data-image-undo]").click()');await choose('invert');assert.ok(await js('document.querySelector("[data-image-redo]").disabled'),'new edit invalidates redo');
 await js('document.querySelector("[data-image-reset]").click()');await choose('blur');
 if(process.env.MIKASA_IMAGE_QA_SCREENSHOT){const shot=await call('Page.captureScreenshot',{format:'png'});await fs.writeFile(process.env.MIKASA_IMAGE_QA_SCREENSHOT,Buffer.from(shot.data,'base64'));}
 await metrics(390,844,true);await visible('image playground mobile');
 await js('document.querySelector("[data-image-picker-button]").click()');assert.ok(await js('(()=>{const r=document.querySelector("[data-image-picker-list]").getBoundingClientRect();return r.width>0&&r.left>=0&&r.right<=innerWidth+1})()'),'mobile illustrated menu fits viewport');
 await js('document.querySelector("[data-method=blur]").dispatchEvent(new KeyboardEvent("keydown",{key:"Escape",bubbles:true}))');assert.ok(await js('document.querySelector("[data-image-picker-list]").hidden'),'Escape closes illustrated combobox');
 await metrics(320,700,true);await visible('image playground narrow mobile');
 await verifyUIKitReference({base,metrics,navigate,js,eventually});
 await verifyJsRuntimeTabs({base,metrics,navigate,key,js,call,eventually,sleep});
 console.log('Guide, compiler benchmarks and native image playground passed: desktop 1440, mobile 390/320, themes, scrolling, motion, real pixel transforms.');
} finally {
 socket?.close();server.close();browser.kill();
 await sleep(300);try{await fs.rm(profile,{recursive:true,force:true});}catch{}
}
