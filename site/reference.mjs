// Render the small Markdown dialect used by the generated command and API catalogs.
// Never pass source HTML through: identifiers, examples and link labels are text.
import {readFile, writeFile, mkdir, readdir} from 'node:fs/promises';
import {join} from 'node:path';
import {renderLibraryComparison} from './library-comparisons.mjs';
import {libraryGroups, allLibraries, catalogGuide, catalogMarkdown, moduleSections, legacyMarkdown} from './library-guides.mjs';
const esc=s=>s.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;');

export const guides=[
  {key:'whats-new', file:'whats-new.md', en:'What’s new', pt:'Novidades'},
  {key:'tests', file:'named-tests.md', en:'Tests', pt:'Testes'},
  {key:'simpler', file:'simpler-code.md', en:'Simpler code', pt:'Código mais simples'},
  {key:'cli-reference', file:'cli-reference.md', en:'CLI reference', pt:'Referência da CLI'},
  {key:'native-cli', file:'native-cli.md', en:'Native CLI tools', pt:'Ferramentas nativas da CLI', after:'cli-reference'},
  {key:'frontend-sdk', file:'frontend-sdk.md', en:'Lightweight CLI SDK (optional)', pt:'SDK CLI leve (opcional)', after:'native-cli'},
  {key:'stdlib-reference', file:'stdlib-reference.md', en:'Standard library API', pt:'API da biblioteca padrão'},
  {key:'precise-stdlib', file:'precise-stdlib.md', en:'Direct imports in generated Rust', pt:'Importações diretas no Rust gerado', after:'stdlib-reference'},
  {key:'module-visibility', file:'module-visibility.md', en:'Explicit module visibility', pt:'Visibilidade explícita de módulos', after:'generics'},
  {key:'portable-std', file:'portable-std.md', en:'Portable array, vector and value helpers', pt:'Arrays, vetores e valores portáteis', after:'stdlib-reference'},
  {key:'stdlib-numeric', file:'stdlib-numeric.md', en:'Numbers and collections', pt:'Números e coleções', after:'stdlib-reference'},
  {key:'portable-text', file:'portable-text.md', en:'Portable text and checksums', pt:'Texto portátil e somas de verificação', after:'stdlib-reference'},
  {key:'native-memory', file:'native-memory.md', en:'Native memory, layout and byte buffers', pt:'Memória nativa, layout e buffers de bytes', after:'stdlib-reference'},
  {key:'aot-stdlib-coverage', file:'aot-stdlib-coverage.md', en:'AOT standard library coverage', pt:'Cobertura da biblioteca padrão no AOT', after:'stdlib-reference'},
  {key:'native-uikit-signal', file:'native-uikit-signal.md', en:'UIKit SignalBridge (native IPC)', pt:'SignalBridge do UIKit (IPC nativo)', after:'stdlib-reference'},
  {key:'concurrency', file:'concurrency.md', en:'Native threads and sync', pt:'Threads nativas e sync', after:'stdlib-reference'},
  {key:'system-platform-classes', file:'system-platform-classes.md', en:'System platform classes', pt:'Classes de plataforma do sistema', after:'stdlib-reference'},
  {key:'native-time', file:'native-time.md', en:'Native time', pt:'Tempo nativo', after:'stdlib-reference'},
  {key:'native-collections', file:'native-collections.md', en:'Native generic collections', pt:'Coleções genéricas nativas', after:'stdlib-reference'},
  {key:'native-services', file:'native-services.md', en:'Shared native services', pt:'Serviços nativos compartilhados', after:'stdlib-reference'},
  {key:'native-streams', file:'astra-native-streams.md', en:'Native I/O and sockets', pt:'I/O nativo e sockets', after:'stdlib-reference'},
  {key:'derives', file:'derives.md', en:'Derives', pt:'Derives', after:'stdlib-reference'},
  {key:'debugging-library', file:'debugging-library.md', en:'Debug diagnostics', pt:'Diagnósticos de debug', after:'stdlib-reference'},
  {key:'types', file:'types.md', en:'Types and inference', pt:'Tipos e inferência', after:'generics'},
  {key:'repr', file:'repr.md', en:'Type representations (repr)', pt:'Representações de tipos (repr)', after:'generics'},
  {key:'property-wrappers', file:'property-wrappers.md', en:'Property wrappers', pt:'Wrappers de propriedades', after:'repr'},
  {key:'deprecation', file:'deprecation.md', en:'Deprecation annotations', pt:'Anotações de descontinuação', after:'property-wrappers'},
  {key:'generics', file:'mikasa-generics.md', en:'Generics', pt:'Funções genéricas'},
  {key:'collections', file:'astra-collections.md', en:'Collections', pt:'Coleções'},
  {key:'ownership', file:'astra-ownership.md', en:'Ownership', pt:'Ownership'},
  {key:'lifetimes', file:'astra-lifetimes.md', en:'Optional lifetimes', pt:'Lifetimes opcionais'},
  {key:'slices', file:'astra-slices.md', en:'Slices', pt:'Fatias'},
  {key:'result', file:'astra-result.md', en:'Result', pt:'Result'},
  {key:'capabilities', file:'blood-inspiracao.md', en:'Capabilities', pt:'Capacidades'},
  {key:'safety', file:'astra-safety.md', en:'Backend safety', pt:'Segurança dos backends'},
  {key:'astra', file:'astra-vm.md', en:'Astra VM', pt:'Astra VM', after:'safety'},
  {key:'jit', file:'astra-jit.md', en:'JIT', pt:'JIT'},
  {key:'c-interop', file:'mikasa-c-interop.md', en:'C and C++', pt:'C e C++'},
  {key:'project', file:'project-cli.md', en:'Project commands', pt:'Comandos de projeto'},
  {key:'native-packages', file:'native-packages.md', en:'Native AOT packages', pt:'Pacotes para AOT nativo', after:'project'},
  {key:'proofs', file:'mikasa-proof.md', en:'Proofs', pt:'Provas'},
  {key:'architecture', file:'architecture.md', en:'Architecture', pt:'Arquitetura'},
  {key:'checked', file:'checked-programs.md', en:'Checked programs', pt:'Programas verificados'},
  {key:'files', file:'portable-files.md', en:'Files', pt:'Arquivos'},
  {key:'stdlib-guide', file:'stdlib-data-io.md', en:'Data, files, and HTTP', pt:'Dados, arquivos e HTTP'},
  {key:'pqc', file:'pqc-quickstart.md', en:'Post-quantum keys', pt:'Chaves pós-quânticas'},
  {key:'borrows', file:'borrow-explain.md', en:'Borrow diagnostics', pt:'Diagnóstico de empréstimos'},
  {key:'native-size', file:'native-size.md', en:'Native size', pt:'Tamanho nativo'},
  catalogGuide,
  ...libraryGroups.flatMap(group=>allLibraries.filter(lib=>lib.group===group.id).map(lib=>({...lib,after:'library-index'}))),
];

const fileRoutes=new Map(guides.map(guide=>[guide.file, guide.key]));
// Old async guide links must converge on one canonical, backend-neutral API.
for(const file of ['native-async-syntax.md','async-rust.md']) fileRoutes.set(file,'async');

function sitePath(locale, key, hash=''){
  return '/mikasa/docs/'+(locale==='en'?'':'pt-br/')+key+'/'+hash;
}

// Link type positions only, never code blocks, link labels or arbitrary prose.
function signature(text,locale){
  return esc(text).replace(/(:\s*|-&gt;\s*)(Buffer|TlsConfig|TlsListener|TlsStream|HttpRequest|HttpResponse|HttpServer|ServerRequest)\b/g,(_,prefix,type)=>{
    const href=type==='Buffer'?sitePath(locale,'native-buffer'):type.startsWith('Tls')?sitePath(locale,'native-tls-classes','#'+type.toLowerCase()):sitePath(locale,'native-http-classes','#'+type.toLowerCase());
    return prefix+'<a href="'+href+'">'+type+'</a>';
  });
}

function inline(s,locale){
  const pattern=/`([^`]+)`|\[((?:`[^`]*`|[^\]`])+)\]\(([^\s)]+)\)|\*\*([^*]+)\*\*/g;
  let out='', idx=0;
  for(const m of s.matchAll(pattern)){
    out+=signature(s.slice(idx,m.index),locale); idx=m.index+m[0].length;
    if(m[1]) out+='<code>'+signature(m[1],locale)+'</code>';
    else if(m[4]) out+='<strong>'+esc(m[4])+'</strong>';
    else {
      const base='https://github.com/liy77/mikasa/blob/main/docs/'+locale+'/';
      const url=new URL(m[3],base);
      if(url.protocol!=='https:') throw new Error('Unsupported reference link: '+m[3]);
      let dest=url.href;
      const file=url.pathname.split('/').pop();
      const lang=url.pathname.includes('/docs/pt-br/')?'pt-br':url.pathname.includes('/docs/en/')?'en':locale;
      if(fileRoutes.has(file) && url.pathname.includes('/liy77/mikasa/')) dest=sitePath(lang, fileRoutes.get(file), url.hash);
      if(m[3].startsWith('#')) dest=m[3];
      out+='<a href="'+esc(dest)+'">'+esc(m[2]).replace(/`([^`]+)`/g,'<code>$1</code>')+'</a>';
    }
  }
  return out+signature(s.slice(idx),locale);
}

// The canonical Markdown remains readable on GitHub: the HTML comments
// delimit three ordinary headings and fenced examples. Only this fixed
// directive is accepted; arbitrary author HTML is still escaped.
const jsRuntimes = [{id:'node',label:'Node.js'},{id:'bun',label:'Bun'},{id:'deno',label:'Deno'}];
function renderJsRuntimeTabs(lines,locale) {
  const bodies=new Map();
  let active=null,fenced=false;
  for(const line of lines){
    if(!fenced && line.startsWith('### ')){
      const runtime=jsRuntimes.find(item=>item.label===line.slice(4));
      if(!runtime||bodies.has(runtime.id))throw Error('Invalid or repeated @js runtime heading: '+line);
      active=runtime.id;bodies.set(active,[]);continue;
    }
    if(!active){if(line.trim())throw Error('Content before @js runtime heading');continue;}
    if(line.startsWith('```'))fenced=!fenced;
    bodies.get(active).push(line);
  }
  if(fenced||[...bodies.keys()].join(',')!=='node,bun,deno')throw Error('Expected complete Node.js, Bun and Deno runtime examples');
  const label=locale==='pt-br'?'Escolha o runtime JavaScript':'Choose a JavaScript runtime';
  const tabs=jsRuntimes.map(({id,label},i)=>'<button type="button" role="tab" id="js-runtime-tab-'+id+'" aria-controls="js-runtime-panel-'+id+'" aria-selected="'+(i===0)+'" tabindex="'+(i===0?'0':'-1')+'" data-runtime-tab="'+id+'"><span class="runtime-mark runtime-'+id+'" aria-hidden="true"></span>'+esc(label)+'</button>').join('');
  const panels=jsRuntimes.map(({id,label})=>'<section class="runtime-panel" id="js-runtime-panel-'+id+'" data-runtime-panel="'+id+'"><h3 class="runtime-heading">'+esc(label)+'</h3>'+markdown(bodies.get(id).join('\n'),locale)+'</section>').join('');
  return '<div class="runtime-examples" data-js-runtime-tabs><div class="runtime-tablist" role="tablist" aria-label="'+esc(label)+'" hidden>'+tabs+'</div>'+panels+'</div>';
}

export function markdown(text,locale){
  const lines=text.replaceAll('\r','').split('\n'), out=[],ids=new Set();
  const fmt=s=>inline(s,locale);
  for(let i=0;i<lines.length;){
    let l=lines[i++]; if(!l.trim())continue;
    if(l==='<!-- js-runtime-tabs:start -->'){
      const block=[];
      while(i<lines.length && lines[i]!=='<!-- js-runtime-tabs:end -->')block.push(lines[i++]);
      if(i===lines.length)throw Error('Unclosed @js runtime tabs');
      i++;out.push(renderJsRuntimeTabs(block,locale));continue;
    }
    if(l==='<!-- cli-help:start -->'){
      const block=[];
      while(i<lines.length&&lines[i]!=='<!-- cli-help:end -->')block.push(lines[i++]);
      if(i===lines.length)throw Error('Unclosed CLI help block');
      i++;
      const title=locale==='pt-br'?'Opções completas (--help)':'Full options (--help)';
      out.push('<details class="cli-help"><summary>'+esc(title)+'</summary>'+markdown(block.join('\n'),locale)+'</details>');
      continue;
    }
    const fence=/^```([\w-]*)\s*$/.exec(l);
    if(fence){const code=[];while(i<lines.length&&lines[i]!=='```')code.push(lines[i++]);
      if(i===lines.length)throw Error('Unclosed reference code fence');i++;
      const lang=({mika:'mikasa',mikasa:'mikasa',bash:'shell',sh:'shell',shell:'shell',rust:'rust',toml:'toml',json:'json',js:'javascript',javascript:'javascript',ts:'typescript',typescript:'typescript'})[fence[1]]||'text';
      out.push('<pre><code data-lang="'+lang+'">'+esc(code.join('\n'))+'</code></pre>');continue;}
    // Render only explicitly local, static raster captures. Do not turn
    // arbitrary author HTML or external Markdown image URLs into embeds.
    const screenshot=/^!\[([^\]\r\n]+)\]\(https:\/\/liy77\.github\.io\/mikasa\/assets\/([a-z0-9][a-z0-9._-]*\.(?:png|webp|jpe?g))\)$/i.exec(l);
    if(screenshot){const src='/mikasa/assets/'+esc(screenshot[2]);out.push('<figure class="doc-screenshot"><a class="doc-screenshot-link" href="'+src+'"><img src="'+src+'" alt="'+esc(screenshot[1])+'" loading="lazy" decoding="async"></a></figure>');continue;}
    const h=/^(#{1,6}) (.+)$/.exec(l); if(h){
      const stem=h[2].toLowerCase().normalize('NFC').replace(/[^\p{L}\p{N}_ -]/gu,'').trim().replace(/\s+/g,'-') || 'section';
      let id=stem,k=1;while(ids.has(id))id=stem+'-'+k++;ids.add(id);
      out.push('<h'+h[1].length+' id="'+esc(id)+'">'+fmt(h[2])+'</h'+h[1].length+'>');continue;}
    if(/^> ?/.test(l)){
      const quote=[l.replace(/^> ?/,'')];
      while(i<lines.length&&/^> ?/.test(lines[i])) quote.push(lines[i++].replace(/^> ?/,''));
      out.push('<blockquote><p>'+fmt(quote.join(' '))+'</p></blockquote>');continue;}
    if(/^[-*] /.test(l)){const items=[l.slice(2)];while(i<lines.length&&/^[-*] /.test(lines[i]))items.push(lines[i++].slice(2));
      out.push('<ul>'+items.map(x=>'<li>'+fmt(x)+'</li>').join('')+'</ul>');continue;}
    if(/^\d+\. /.test(l)){const items=[l.replace(/^\d+\. /,'')];while(i<lines.length&&/^\d+\. /.test(lines[i]))items.push(lines[i++].replace(/^\d+\. /,''));
      out.push('<ol>'+items.map(x=>'<li>'+fmt(x)+'</li>').join('')+'</ol>');continue;}
    if(l.startsWith('|')&&/^\|[ :|-]+\|$/.test(lines[i]||'')){
      const cells=x=>x.trim().replace(/^\||\|$/g,'').split(/(?<!\\)\|/).map(c=>fmt(c.trim().replaceAll('\\|','|')));
      const head=cells(l);i++;const body=[];while(i<lines.length&&lines[i].startsWith('|'))body.push(cells(lines[i++]));
      out.push('<div class="table-scroll"><table><thead><tr>'+head.map(c=>'<th scope="col">'+c+'</th>').join('')+'</tr></thead><tbody>'+body.map(r=>'<tr>'+r.map(c=>'<td>'+c+'</td>').join('')+'</tr>').join('')+'</tbody></table></div>');continue;}
    const p=[l];while(i<lines.length&&lines[i].trim()&&!/^(?:#|```|[-*] |\d+\. |>|\|)/.test(lines[i]))p.push(lines[i++]);
    out.push('<p>'+fmt(p.join(' '))+'</p>');
  }
  return out.join('\n');
}

// The authored class page retains its side-by-side example. Render the
// introduction and inheritance contract from the canonical guide, not a
// second, potentially stale description of backend support.
export function refreshClassGuide(html, md, locale) {
  const parts=md.replaceAll('\r','').split(/^## /m);
  if(parts.length<3) throw Error('Missing inheritance section: '+locale);
  const intro=parts[0].trim().split(/\n\n+/).at(-1);
  const inheritance=markdown(intro+'\n\n## '+parts[1],locale);
  const pattern=/(<h1>[^<]+<\/h1>\s*)<p>[\s\S]*?<\/p>(?=\s*<h2 id="members">)/;
  if(!pattern.test(html)) throw Error('Missing class guide introduction: '+locale);
  return html.replace(pattern,(_,head)=>head+inheritance);
}

function articleFor(md, locale, key, label){
  const home=locale==='en'?'../../':'../../../';
  const docs=locale==='en'?'../':'../';
  const docsLabel=locale==='en'?'Docs':'Documentação';
  const homeLabel=locale==='en'?'Home':'Início';
  const body=markdown(md, locale).replace(/^<h1 id="[^"]+">[\s\S]*?<\/h1>\n?/,'');
  return '<nav class="breadcrumbs" aria-label="Breadcrumb"><ol><li><a href="'+home+'">'+homeLabel+'</a></li><li><a href="'+docs+'">'+docsLabel+'</a></li><li aria-current="page">'+esc(label)+'</li></ol></nav>'
    +(key==='astra'?'<img class="astra-mark" width="160" height="160" alt="" src="'+home+'assets/astra-logo.svg">':'')
    +'<p class="eyebrow">' +(locale==='en'?'Reference':'Referência')+'</p>'
    +'<h1 id="'+esc(key)+'">'+esc(label)+'</h1>'
    +renderLibraryComparison(key,locale)+body;
}

// Keep the new reference links in one registry, rather than copying the same
// four links into every static EN/PT guide. Staging runs before the shared MUI
// guide transformation, so mobile search sees these same links.
export function appendGuideNav(html,locale) {
  for(const anchor of new Set(guides.filter(g=>g.after).map(g=>g.after))) {
    const added=guides.filter(g=>g.after===anchor && !html.includes('data-reference-nav href="'+sitePath(locale,g.key)+'"'));
    if(!added.length) continue;
    const target='<a data-reference-nav href="'+sitePath(locale,anchor)+'">'+esc(guides.find(g=>g.key===anchor)[locale==='en'?'en':'pt'])+'</a>';
    const link=g=>'<a data-reference-nav href="'+sitePath(locale,g.key)+'">'+esc(g[locale==='en'?'en':'pt'])+'</a>';
    const links=[];
    if(anchor==='library-index'){
      for(const group of libraryGroups){
        const items=added.filter(g=>g.group===group.id);
        if(items.length)links.push('<p class="docs-group">'+esc(group[locale==='en'?'en':'pt'])+'</p>',...items.map(link));
      }
      links.push('<p class="docs-group">'+(locale==='en'?'Runtime guides':'Guias do runtime')+'</p>');
    }else links.push(...added.map(link));
    html=html.replace(target,target+'\n'+links.join('\n'));
  }
  return html;
}

async function extendStagedNav(docs,locale) {
  const files=[join(docs,'index.html')];
  for(const dir of await readdir(docs,{withFileTypes:true})) {
    if(dir.isDirectory() && dir.name!=='pt-br') files.push(join(docs,dir.name,'index.html'));
  }
  for(const file of files) {
    let html;
    try { html=await readFile(file,'utf8'); }
    catch(error) { if(error.code==='ENOENT') continue; throw error; }
    const updated=appendGuideNav(html,locale);
    if(updated!==html) await writeFile(file,updated);
  }
}

export async function renderReferences(source,stage){
  for(const locale of ['en','pt-br']){
    const prefix=locale==='en'?'':'pt-br/';
    const docs=join(stage,'docs',prefix);
    await extendStagedNav(docs,locale);
    const classesFile=join(docs,'classes','index.html');
    const classesPage=await readFile(classesFile,'utf8');
    const classesMd=await readFile(join(source,'..','docs',locale,'classes.md'),'utf8');
    await writeFile(classesFile,refreshClassGuide(classesPage,classesMd,locale));
    const template=await readFile(join(docs,'agents/index.html'),'utf8');
    const reference=await readFile(join(source,'..','docs',locale,'stdlib-reference.md'),'utf8');
    const sections=moduleSections(reference);
    // The existing Libraries page is the natural entry point. Put the
    // complete per-library index just below its title, ahead of legacy guides.
    const librariesFile=join(docs,'libraries','index.html');
    const librariesPage=await readFile(librariesFile,'utf8');
    const catalog=markdown(catalogMarkdown(locale),locale).replace(/^<h1[^>]*>[^<]*<\/h1>\n?/,'');
    const catalogBlock='<section class="library-catalog" aria-label="'+(locale==='en'?'Library catalogue':'Catálogo de bibliotecas')+'">'+catalog+'</section>';
    const titled=/<article class="prose">[\s\S]*?<h1\b[^>]*>[\s\S]*?<\/h1>/;
    if(!titled.test(librariesPage)) throw Error("Library catalogue entry has no article title: "+locale);
    await writeFile(librariesFile,librariesPage.replace(titled,match=>match+catalogBlock));
    for(const guide of guides){
      const route=sitePath(locale, guide.key);
      const alternate=sitePath(locale==='en'?'pt-br':'en', guide.key);
      const label=locale==='en'?guide.en:guide.pt;
      let md;
      if(guide.catalog) md=catalogMarkdown(locale);
      else if(guide.section){
        let manual=guide.manual?await readFile(join(source,'..','docs',locale,guide.manual),'utf8'):'';
        if(guide.manualSection){
          const parts=[...moduleSections(manual)];
          const selected=guide.manualSection==='atomic'?parts.slice(0,1):parts.slice(1);
          const preamble=manual.split(/^## /m)[0];
          manual=preamble+selected.map(([heading,body])=>'## '+heading+'\n\n'+body+'\n').join('\n');
        }
        const exampleSource=guide.example&&!guide.demo?await readFile(join(source,'..',guide.example),'utf8'):'';
        md=legacyMarkdown(guide,locale,sections,manual,exampleSource);
      }else{
        md=await readFile(join(source,'..','docs',locale,guide.file),'utf8');
        if(guide.key==='stdlib-reference'){
          md=md.replace(/^(- \[([^\]]+)\])\(#[^)]+\)$/gm,(match,label,module)=>{
            const lib=allLibraries.find(l=>l.section===module);
            return lib?label+'('+lib.file+')':match;
          });
          md=md.replace(/^(## (?:Module index|Índice de módulos))$/m,'$1\n\n'+(locale==='en'?'[Open the complete library catalogue, including math, documents, QUIC, MQTT, WebSocket and ZIP](library-index.md).':'[Abra o catálogo completo de bibliotecas, incluindo matemática, documentos, QUIC, MQTT, WebSocket e ZIP](library-index.md).'));
        }
      }
      const article=articleFor(md, locale, guide.key, label);
      let html=template.replace(/<article class="prose">[\s\S]*?<\/article>/,()=>'<article class="prose'+(guide.catalog?' library-catalog':'')+'">'+article+'</article>')
        .replace(/<title>[\s\S]*?<\/title>/,'<title>'+label+' | Mikasa</title>')
        .replace(/(<meta name="description" content=")[^"]*/,'$1'+label+' · Mikasa &amp; Astra')
        .replace(/(<link rel="canonical" href=")[^"]+/,'$1https://liy77.github.io'+route)
        .replace(/(<(?:a|link)\b[^>]*hreflang="([^"]+)"[^>]*href=")[^"]+/g,(_,s,lang)=>s+(lang.toLowerCase()===locale|| (locale==='pt-br'&&lang.toLowerCase()==='pt-br') ? route:alternate))
        .replace(/(<a\b[^>]*href="[^"]*agents\/") aria-current="page"/g,'$1');
      html=html.replace(/ aria-current="page"/g,'');
      html=html.replace('data-reference-nav href="'+route+'"','data-reference-nav aria-current="page" href="'+route+'"');
      const index=guides.findIndex(item=>item.key===guide.key);
      const prev=guides[index-1], next=guides[index+1];
      const prevLabel=locale==='en'?'Previous':'Anterior';
      const nextLabel=locale==='en'?'Next':'Próxima';
      const pager='<nav class="docs-pager" aria-label="Adjacent pages">'
        +(prev?'<a href="'+sitePath(locale, prev.key)+'">'+prevLabel+': '+(locale==='en'?prev.en:prev.pt)+'</a>':'<span></span>')
        +(next?'<a href="'+sitePath(locale, next.key)+'">'+nextLabel+': '+(locale==='en'?next.en:next.pt)+'</a>':'<span></span>')
        +'</nav>';
      html=html.replace('</article>', pager+'</article>');
      await mkdir(join(docs,guide.key),{recursive:true});
      await writeFile(join(docs,guide.key,'index.html'),html);
    }
    for(const old of ['native-tasks','native-async-syntax','async-rust']) {
      const route=sitePath(locale,'async');
      const label=locale==='en'?'Async / await, tasks and promises':'Async / await, tarefas e promises';
      await mkdir(join(docs,old),{recursive:true});
      await writeFile(join(docs,old,'index.html'),`<!doctype html><html lang="${locale}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta http-equiv="refresh" content="0;url=${route}"><link rel="canonical" href="https://liy77.github.io${route}"><title>${label} | Mikasa</title></head><body><main><h1>${label}</h1><p><a href="${route}">${label}</a></p></main></body></html>`);
    }
  }
  // Source docs sometimes point at a heading that exists only in the other language.
  // Keep the page link and drop a fragment the target page does not define.
  const pages=new Map();
  for(const locale of ['en','pt-br']){
    const prefix=locale==='en'?'':'pt-br/';
    for(const guide of guides){
      const file=join(stage,'docs',prefix,guide.key,'index.html');
      const html=await readFile(file,'utf8');
      pages.set(sitePath(locale, guide.key), {file, html, ids:new Set([...html.matchAll(/\sid="([^"]+)"/g)].map(m=>m[1]))});
    }
  }
  for(const page of pages.values()){
    const next=page.html.replace(/href="(\/mikasa\/docs\/[^"#]+\/)#([^"]+)"/g,(full, path, hash)=>{
      const target=pages.get(path);
      if(!target || target.ids.has(decodeURIComponent(hash))) return full;
      return 'href="'+path+'"';
    });
    if(next!==page.html) await writeFile(page.file, next);
  }
}
