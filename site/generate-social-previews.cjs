// Run after site/build.mjs. Only artwork regeneration needs playwright-core and Chromium.
// The static PNGs in assets are what social crawlers and the Pages build consume.
const {chromium}=require('playwright-core');
const {readFileSync,readdirSync}=require('node:fs');
const {resolve,join}=require('node:path');

const assets=join(__dirname,'assets');
const stage=resolve(process.argv[2] || join(__dirname,'dist'),'assets');
const bird=readdirSync(stage).find(file=>/^mikasa-bird-web-[0-9a-f]+\.svg$/.test(file));
if(!bird)throw Error('Build the site first and pass its output directory.');
function embed(file,type){
  return 'data:'+type+';base64,'+readFileSync(file).toString('base64');
}
const art=embed(join(assets,'flight-lines.svg'),'image/svg+xml');
const logo=embed(join(stage,bird),'image/svg+xml');
const font=embed(join(assets,'geist-latin-wght-normal.woff2'),'font/woff2');
const mono=embed(join(assets,'geist-mono-latin-wght-normal.woff2'),'font/woff2');
const cards={
  home:['en','Programming language','Mikasa','Small syntax.','Native code.','Astra AOT'],
  'docs-en':['en','Mikasa / Docs','Mikasa','Language guide','& API reference','Documentation'],
  'docs-pt-br':['pt-BR','Mikasa / Docs','Mikasa','Guia da linguagem','e referência de APIs','Documentação'],
  'benchmarks-en':['en','Mikasa / Astra AOT','Benchmarks','Compile time, runtime','& binary size','Performance'],
  'benchmarks-pt-br':['pt-BR','Mikasa / Astra AOT','Desempenho','Compilação, execução','e tamanho dos binários','Medições'],
  'effect-en':['en','Mikasa / Playground','@effect','Learn by running','native effects.','Interactive examples'],
  'effect-pt-br':['pt-BR','Mikasa / Playground','@effect','Aprenda executando','efeitos nativos.','Exemplos interativos']
};

function template([lang,label,title,first,last,foot]){
  return `<!doctype html><html lang="${lang}"><meta charset="utf-8">
<style>
  @font-face{font-family:Geist;src:url("${font}");font-weight:100 900}
  @font-face{font-family:Mono;src:url("${mono}");font-weight:100 900}
  body{margin:0;background:#09090b;color:white;font:520 23px Mono;overflow:hidden}
  main{position:relative;height:630px;overflow:hidden;background:
    linear-gradient(90deg,#09090bdd,transparent),
    radial-gradient(circle,#ffffff20 .85px,transparent 1px) 0 0/6px 6px,
    linear-gradient(#ffffff12 1px,transparent 1px) center/100% 175px,
    linear-gradient(90deg,#ffffff13 1px,transparent 1px) center/175px 100%}
  img{display:block;position:absolute}
  .lines{width:770px;top:34px;left:465px}
  .mark{width:540px;top:25px;left:615px;filter:drop-shadow(0 16px 22px #17010844)}
  section{position:absolute;top:109px;left:78px}
  small{font:550 21px Mono;letter-spacing:2px;text-transform:uppercase;color:#d7d7dd}
  b{color:#ff4761}
  h1{font:640 ${title.length>8?92:146}px/.98 Geist;letter-spacing:-.052em;margin:34px 0 24px -.045em}
  p{margin:0;font:510 45px/1.13 Geist;letter-spacing:-.032em}
  footer{position:absolute;left:78px;right:78px;bottom:47px;border-top:1px solid #424248;padding-top:21px;color:#bdbdc8;display:flex;justify-content:space-between;font-size:19px}
</style>
<main><img class="lines" src="${art}"><img class="mark" src="${logo}">
<section><small><b>//</b> ${label}</small><h1>${title}</h1>
<p>${first}<br><b>${last}</b></p></section>
<footer><span>liy77.github.io/mikasa</span><span>${foot}</span></footer></main></html>`;
}

(async()=>{
  const browser=await chromium.launch(process.env.MIKASA_BROWSER_BIN?{executablePath:process.env.MIKASA_BROWSER_BIN}:{});
  try{
    const page=await browser.newPage({viewport:{width:1200,height:630},deviceScaleFactor:1});
    for(const [name,card] of Object.entries(cards)){
      await page.setContent(template(card));
      await page.evaluate(async()=>{
        await document.fonts.ready;
        await Promise.all(Array.from(document.images,image=>image.decode()));
        if(document.querySelector('section').getBoundingClientRect().right>710)throw Error('Title overlaps illustration');
      });
      await page.screenshot({path:join(assets,'social-'+name+'.png')});
    }
  }finally{await browser.close()}
})();
