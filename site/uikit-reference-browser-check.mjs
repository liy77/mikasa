import assert from 'node:assert/strict';

export async function verifyUIKitReference({base,metrics,navigate,js,eventually}){
 for(const locale of ['','pt-br/']){
  for(const [width,height,mobile] of [[1440,900,false],[320,700,true]]){
   await metrics(width,height,mobile);
   await navigate(base+locale+'native-uikit/');
   const page=await js(`(()=>{
    const article=document.querySelector('article.prose'), ids=[...document.querySelectorAll('[id]')].map(n=>n.id);
    const local=[...article.querySelectorAll('a[href^="#"]')];
    const tableScroll=[...article.querySelectorAll('.table-scroll')];
    return {title:article.querySelector('h1').textContent,anchors:local.length,valid:local.every(a=>document.getElementById(decodeURIComponent(a.hash.slice(1)))),unique:ids.length===new Set(ids).size,fit:document.documentElement.scrollWidth<=innerWidth+1,tables:tableScroll.length,tableFit:tableScroll.every(el=>el.getBoundingClientRect().width<=innerWidth+1),methods:['Window::new','capture(','slider_event(','begin_container(','SignalBridge','desktop_glass'].every(x=>article.textContent.includes(x))};
   })()`);
   assert.ok(page.title.includes('@uikit')&&page.anchors>=9&&page.valid&&page.unique&&page.fit&&page.tableFit&&page.tables>=6&&page.methods,JSON.stringify({locale,width,...page}));
   await js('document.querySelector("article.prose .doc-screenshot").scrollIntoView()');
   await eventually(()=>js('(()=>{const img=document.querySelector("article.prose .doc-screenshot img");return img.complete&&img.naturalWidth===640&&img.getBoundingClientRect().width<=innerWidth+1})()'),'UIKit screenshot '+locale+width);
   await navigate(base+locale+'mocidaui/');
   assert.ok(await js('!!document.querySelector("article.prose a[href$=\\\"/native-uikit/\\\"]")'),'MocidaUI links to UIKit '+locale);
  }
 }
 console.log('UIKit reference passed: EN/PT-BR, desktop 1440/mobile 320, local contents, readable scroll tables, real image, MocidaUI navigation.');
}
