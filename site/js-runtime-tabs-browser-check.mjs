// Reusable real-browser check, driven by the existing guide CDP harness.
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';

export async function verifyJsRuntimeTabs({base,metrics,navigate,key,js,call,eventually,sleep}) {
  const ready=()=>eventually(()=>js('document.querySelector("[data-js-runtime-tabs]")?.hasAttribute("data-enhanced")'),'runtime tabs enhanced');
  const state=()=>js(`(()=>{
    const root=document.querySelector('[data-js-runtime-tabs]');
    const tabs=[...root.querySelectorAll('[role=tab]')],panels=[...root.querySelectorAll('[role=tabpanel]')];
    const active=panels.find(p=>!p.hidden),code=active.querySelector('pre code');
    return {
      active:active.dataset.runtimePanel,
      labels:tabs.map(t=>t.textContent.trim()),
      selected:tabs.filter(t=>t.getAttribute('aria-selected')==='true').length,
      tabstops:tabs.filter(t=>t.tabIndex===0).length,
      visible:panels.filter(p=>!p.hidden&&p.getBoundingClientRect().height>0).length,
      relation:panels.every(p=>document.getElementById(p.getAttribute('aria-labelledby'))?.getAttribute('aria-controls')===p.id),
      lang:code.dataset.lang,
      keyword:getComputedStyle(code.querySelector('.tok-keyword')).color,
      string:getComputedStyle(code.querySelector('.tok-string')).color,
      number:getComputedStyle(code.querySelector('.tok-number')).color,
      type:code.querySelector('.tok-type')?getComputedStyle(code.querySelector('.tok-type')).color:null,
      marks:tabs.map(t=>{const logo=t.querySelector('.runtime-mark');return {mask:getComputedStyle(logo).maskImage,mono:getComputedStyle(logo).backgroundColor===getComputedStyle(t).color};}),
      focus:document.activeElement.id,
      fits:root.getBoundingClientRect().right<=innerWidth+1&&root.getBoundingClientRect().left>=0&&document.documentElement.scrollWidth<=innerWidth+1&&tabs.every(t=>t.clientWidth+1>=t.scrollWidth&&t.getBoundingClientRect().height>=40)
    };
  })()`);
  const check=async(id,lang)=>{
    const s=await state();
    assert.equal(s.active,id);
    assert.equal(s.lang,lang);
    assert.deepEqual(s.labels,['Node.js','Bun','Deno']);
    assert.deepEqual([s.selected,s.tabstops,s.visible,s.relation,s.fits],[1,1,1,true,true]);
    assert.equal(new Set([s.keyword,s.string,s.number]).size,3,'actual syntax color distinction');
    if(lang==='typescript')assert.ok(s.type&&s.type!==s.keyword,'TypeScript type color');
    for(const [i,mark] of s.marks.entries()){
      assert.ok(mark.mono,'mark follows the tab foreground color');
      assert.ok(mark.mask.includes(['nodejs-mark.svg','bun-mark.svg','deno-mark.svg'][i]),mark.mask);
    }
    return s;
  };
  const scroll=async()=>{
    await js('(()=>{const root=document.querySelector("[data-js-runtime-tabs]");root.scrollIntoView({block:"start"});const header=document.querySelector(".site-header").getBoundingClientRect().bottom,guide=document.querySelector(".guide-disclosure")?.getBoundingClientRect().bottom||0;window.scrollBy(0,root.getBoundingClientRect().top-Math.max(header,guide)-10)})()');
    await sleep(150);
  };
  const shot=async name=>{
    if(!process.env.MIKASA_JS_QA_SCREENSHOT_PREFIX)return;
    await scroll();
    const image=await call('Page.captureScreenshot',{format:'png'});
    await fs.writeFile(process.env.MIKASA_JS_QA_SCREENSHOT_PREFIX+'-'+name+'.png',Buffer.from(image.data,'base64'));
  };
  const theme=async desired=>{
    for(let i=0;i<4;i++){
      if(await js('getComputedStyle(document.documentElement).colorScheme')===desired)return;
      await js('document.querySelector(".theme-toggle").click()');
      await sleep(50);
    }
    throw Error('could not activate '+desired+' theme');
  };

  await metrics(1440,900,false);
  await navigate(base+'native-js/');
  await ready();await theme('dark');await scroll();
  await check('node','javascript');
  await js('document.getElementById("js-runtime-tab-node").focus()');
  await key('ArrowRight','ArrowRight',39);
  let s=await check('bun','typescript');
  assert.equal(s.focus,'js-runtime-tab-bun');
  const dark=s.keyword;
  await shot('desktop-dark-bun');
  await key('End','End',35);s=await check('deno','typescript');
  assert.equal(s.focus,'js-runtime-tab-deno');
  await key('ArrowRight','ArrowRight',39);await check('node','javascript');
  await key('ArrowLeft','ArrowLeft',37);await check('deno','typescript');
  await key('Home','Home',36);await check('node','javascript');
  await js('document.getElementById("js-runtime-tab-bun").click()');
  await theme('light');
  assert.notEqual((await check('bun','typescript')).keyword,dark,'theme updates syntax palette');
  await shot('desktop-light-bun');
  const requests=await js(`(async()=>Promise.all([...document.querySelectorAll('.runtime-mark')].map(async mark=>{
    const raw=getComputedStyle(mark).maskImage;
    const url=raw.slice(4,-1).replace(/^["']|["']$/g,'');
    const response=await fetch(url);return response.ok&&(await response.text()).includes('<svg');
  })))()`);
  assert.deepEqual(requests,[true,true,true],'all three local SVG masks load');

  for (const width of [390,320]){
    await metrics(width,844,true);
    await navigate(base+'pt-br/native-js/');
    await ready();await theme('dark');await scroll();await check('node','javascript');
    assert.equal(await js('document.querySelector("[role=tablist].runtime-tablist").getAttribute("aria-label")'),'Escolha o runtime JavaScript');
    await js('document.getElementById("js-runtime-tab-deno").click()');
    await check('deno','typescript');
    if(width===390)await shot('mobile-dark-deno');
  }
  console.log('JS runtime tabs verified: EN/PT-BR, three real SVG masks, token colors, dark/light, keyboard wrap/Home/End, desktop 1440/mobile 390/320.');
}
