import {createHash} from 'node:crypto';
import {mkdir,readFile,readdir,writeFile} from 'node:fs/promises';
import {dirname,join,relative,sep} from 'node:path';

const PROJECT='https://liy77.github.io/mikasa/';
const CARDS=['home','docs-en','docs-pt-br','effect-en','effect-pt-br','benchmarks-en','benchmarks-pt-br','why-en','why-pt-br'];
const decode=value=>value.replace(/&(#x[0-9a-f]+|#\d+|amp|quot|apos|lt|gt|nbsp);/gi,(all,key)=>{
  const normalized=key.toLowerCase();
  if(normalized.startsWith('#')){
    const n=normalized.startsWith('#x')?parseInt(normalized.slice(2),16):Number(normalized.slice(1));
    return Number.isInteger(n)&&n>0&&n<=0x10ffff?String.fromCodePoint(n):all;
  }
  return ({amp:'&',quot:'"',apos:"'",lt:'<',gt:'>',nbsp:' '})[normalized]??all;
});
const escape=value=>String(value).replaceAll('&','&amp;').replaceAll('"','&quot;').replaceAll('<','&lt;').replaceAll('>','&gt;');
const attribute=(tag,key)=>{
  const match=new RegExp('(?:^|\\s)'+key+'\\s*=\\s*(["\'])(.*?)\\1','i').exec(tag);
  return match?decode(match[2]):'';
};
const pathUrl=path=>new URL(path.replace(/(^|\/)index\.html$/,'$1'),PROJECT).href;
function findCanonical(head,path){
  const tag=[...head.matchAll(/<link\b[^>]*>/gi)].map(x=>x[0]).find(x=>attribute(x,'rel').toLowerCase()==='canonical');
  const raw=tag&&attribute(tag,'href');
  if(raw){
    const url=new URL(raw,pathUrl(path));
    if(url.origin===new URL(PROJECT).origin&&url.pathname.startsWith('/mikasa/'))return url.href;
  }
  return pathUrl(path);
}
const meta=(name,content,key='property')=>`  <meta ${key}="${name}" content="${escape(content)}">`;

export function renderSocialMetadata(html,path,versions){
  if(path==='404.html')return html;
  return html.replace(/<head\b[^>]*>[\s\S]*?<\/head>/i,head=>{
    const canonical=findCanonical(head,path);
    const locale=/<html\b[^>]*\blang=["']pt(?:-br)?["']/i.test(html)?'pt-br':'en';
    const pt=locale==='pt-br', home=canonical===PROJECT;
    const benchmark=/\/docs\/(?:pt-br\/|en\/)?benchmarks\/$/.test(new URL(canonical).pathname);
    const effect=/\/docs\/(?:pt-br\/|en\/)?native-effect\/$/.test(new URL(canonical).pathname);
    const why=/\/docs\/(?:pt-br\/)?why\/$/.test(new URL(canonical).pathname);
    const card=why?'why-'+locale:home?'home':effect?'effect-'+locale:benchmark?'benchmarks-'+locale:'docs-'+locale;
    const title=effect?(pt?'Laboratório @effect | Mikasa':'@effect playground | Mikasa'):benchmark?(pt?'Medições de desempenho | Mikasa':'Mikasa benchmarks | Native AOT performance'):
      decode(/<title[^>]*>([\s\S]*?)<\/title>/i.exec(head)?.[1]??'Mikasa').trim();
    const descriptionTag=[...head.matchAll(/<meta\b[^>]*>/gi)].map(x=>x[0]).find(x=>attribute(x,'name').toLowerCase()==='description');
    const description=effect?(pt?
      'Explore efeitos nativos do Mikasa. Execute exemplos de concorrência, tratamento de erros e retentativas e descubra quando usar cada método.':
      'Explore native Mikasa effects. Run concurrency, error handling and retry examples and learn when to use each method.'):benchmark?(pt?
      'Compare tempos de compilação e execução e tamanhos de binários. Consulte metodologia, resultados reais e testes reproduzíveis do Mikasa e Astra.':
      'Compare compilation and runtime measurements and binary sizes. Explore methodology, recorded results and reproducible Mikasa and Astra benchmarks.'):
      (descriptionTag&&attribute(descriptionTag,'content'))||(pt?'Documentação da linguagem Mikasa e do compilador Astra.':'Mikasa language and Astra compiler documentation.');
    const image=new URL('assets/social-'+card+'.png',PROJECT);
    if(versions?.[card])image.searchParams.set('v',versions[card]);
    const alt=why?(pt?'Mikasa: escreva pouco, rode no metal. Comparação de tempo de compilação com C, Rust e Blood.':'Mikasa: write less, run on the metal. Compile time compared with C, Rust and Blood.'):effect?(pt?'@effect no Mikasa. Aprenda executando efeitos nativos.':'Mikasa @effect. Learn by running native effects.'):benchmark?(pt?'Mikasa: medições de desempenho, metodologia e testes reproduzíveis':'Mikasa: reproducible benchmarks, methodology and measured results'):
      home?'Mikasa. Small syntax. Native code. The white Mikasa bird with its red scarf.':
      pt?'Mikasa: documentação da linguagem, bibliotecas e Mikasa Native':'Mikasa: language documentation, libraries and Mikasa Native';
    // Normalize pre-existing OG/Twitter tags once, preserving other head metadata.
    const cleaned=head.replace(/<meta\b[^>]*>/gi,tag=>{
      const key=attribute(tag,'property')||attribute(tag,'name');
      return /^(?:og|twitter):/i.test(key)?'':tag;
    });
    const canonicalTag=[...cleaned.matchAll(/<link\b[^>]*>/gi)].map(x=>x[0]).find(x=>attribute(x,'rel').toLowerCase()==='canonical');
    const canonicalHead=canonicalTag?cleaned.replace(canonicalTag,`<link rel="canonical" href="${escape(canonical)}">`):
      cleaned.replace('</head>',`  <link rel="canonical" href="${escape(canonical)}">\n</head>`);
    const normalized=descriptionTag?canonicalHead.replace(descriptionTag,meta('description',description,'name').trim()):
      canonicalHead.replace('</head>',meta('description',description,'name')+'\n</head>');
    const tags=[
      meta('og:site_name','Mikasa'),meta('og:type','website'),meta('og:locale',pt?'pt_BR':'en_US'),
      meta('og:title',title),meta('og:description',description),meta('og:url',canonical),
      meta('og:image',image.href),meta('og:image:secure_url',image.href),
      meta('og:image:type','image/png'),meta('og:image:width','1200'),meta('og:image:height','630'),meta('og:image:alt',alt),
      meta('twitter:card','summary_large_image','name'),meta('twitter:title',title,'name'),
      meta('twitter:description',description,'name'),meta('twitter:image',image.href,'name'),meta('twitter:image:alt',alt,'name')
    ];
    return normalized.replace('</head>',tags.join('\n')+'\n</head>');
  });
}

async function htmlPages(dir){
  const result=[];
  for(const item of await readdir(dir,{withFileTypes:true})){
    const path=join(dir,item.name);
    if(item.isDirectory())result.push(...await htmlPages(path));
    else if(item.isFile()&&item.name.endsWith('.html'))result.push(path);
  }
  return result;
}

export const englishAliases=[
  ['docs/en/index.html','docs/','Mikasa documentation'],
  ['docs/en/benchmarks/index.html','docs/benchmarks/','Mikasa benchmarks'],
  // The page was first published under this Portuguese name; keep shared links alive.
  ['docs/pt-br/porque/index.html','docs/pt-br/why/','Por que Mikasa?','pt-BR'],
];

export async function renderSocialPreviews(stage){
  const versions={};
  for(const card of CARDS){
    const png=await readFile(join(stage,'assets','social-'+card+'.png'));
    // The social crawler cannot depend on JS, SVG decoding or a generated runtime.
    if(png.subarray(0,8).toString('hex')!=='89504e470d0a1a0a'||png.readUInt32BE(16)!==1200||png.readUInt32BE(20)!==630)
      throw Error('Invalid 1200×630 social preview: '+card);
    versions[card]=createHash('sha256').update(png).digest('hex').slice(0,12);
  }
  // Keep the shared English /docs/en/benchmarks URL working. The canonical
  // English route stays /docs/benchmarks/; do not create duplicate documents.
  for(const [path,target,title,lang='en'] of englishAliases){
    const url=new URL(target,PROJECT).href;
    const file=join(stage,path);
    await mkdir(dirname(file),{recursive:true});
    await writeFile(file,`<!doctype html><html lang="${lang}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="robots" content="noindex"><title>${title}</title><link rel="canonical" href="${url}"><meta http-equiv="refresh" content="0;url=${url}"></head><body><main><h1>${title}</h1><p><a href="${url}">${lang==='en'?'Continue to':'Continuar para'} ${title}</a></p></main></body></html>\n`,{flag:'wx'});
  }
  for(const file of await htmlPages(stage)){
    const path=relative(stage,file).split(sep).join('/');
    const html=await readFile(file,'utf8');
    const updated=renderSocialMetadata(html,path,versions);
    if(updated!==html)await writeFile(file,updated);
  }
}
