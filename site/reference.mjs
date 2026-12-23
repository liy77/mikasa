// Render the small Markdown dialect used by the generated command and API catalogs.
// Never pass source HTML through: identifiers, examples and link labels are text.
import {readFile, writeFile, mkdir} from 'node:fs/promises';
import {join} from 'node:path';
const esc=s=>s.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;');
const routes=['whats-new','cli-reference','stdlib-reference'];
const labels={en:['What’s new','CLI reference','Standard library API'], 'pt-br':['Novidades','Referência da CLI','API da biblioteca padrão']};
function inline(s,locale){
  const pattern=/`([^`]+)`|\[((?:`[^`]*`|[^\]`])+)\]\(([^\s)]+)\)|\*\*([^*]+)\*\*/g;
  let out='', idx=0;
  for(const m of s.matchAll(pattern)){
    out+=esc(s.slice(idx,m.index)); idx=m.index+m[0].length;
    if(m[1]) out+='<code>'+esc(m[1])+'</code>';
    else if(m[4]) out+='<strong>'+esc(m[4])+'</strong>';
    else {
      const base='https://github.com/liy77/mikasa/blob/main/docs/'+locale+'/';
      const url=new URL(m[3],base);
      if(url.protocol!=='https:') throw new Error('Unsupported reference link: '+m[3]);
      let dest=url.href;
      for(const lang of Object.keys(labels)) for(const key of routes){
        if(url.pathname==='/liy77/mikasa/blob/main/docs/'+lang+'/'+key+'.md')
          dest='/mikasa/docs/'+(lang==='en'?'':'pt-br/')+key+'/'+url.hash;
      }
      if(m[3].startsWith('#')) dest=m[3];
      out+='<a href="'+esc(dest)+'">'+esc(m[2]).replace(/`([^`]+)`/g,'<code>$1</code>')+'</a>';
    }
  }
  return out+esc(s.slice(idx));
}
export function markdown(text,locale){
  const lines=text.replaceAll('\r','').split('\n'), out=[],ids=new Set();
  const fmt=s=>inline(s,locale);
  for(let i=0;i<lines.length;){
    let l=lines[i++]; if(!l.trim())continue;
    const fence=/^```([\w-]*)\s*$/.exec(l);
    if(fence){const code=[];while(i<lines.length&&lines[i]!=='```')code.push(lines[i++]);
      if(i===lines.length)throw Error('Unclosed reference code fence');i++;
      const lang=({mika:'mikasa',mikasa:'mikasa',bash:'shell',sh:'shell',shell:'shell',rust:'rust',toml:'toml',json:'json'})[fence[1]]||'text';
      out.push('<pre><code data-lang="'+lang+'">'+esc(code.join('\n'))+'</code></pre>');continue;}
    const h=/^(#{1,6}) (.+)$/.exec(l); if(h){
      const stem=h[2].toLowerCase().normalize('NFC').replace(/[^\p{L}\p{N}_ -]/gu,'').trim().replace(/\s+/g,'-') || 'section';
      let id=stem,k=1;while(ids.has(id))id=stem+'-'+k++;ids.add(id);
      out.push('<h'+h[1].length+' id="'+esc(id)+'">'+fmt(h[2])+'</h'+h[1].length+'>');continue;}
    if(/^[-*] /.test(l)){const items=[l.slice(2)];while(i<lines.length&&/^[-*] /.test(lines[i]))items.push(lines[i++].slice(2));
      out.push('<ul>'+items.map(x=>'<li>'+fmt(x)+'</li>').join('')+'</ul>');continue;}
    if(l.startsWith('|')&&/^\|[ :|-]+\|$/.test(lines[i]||'')){
      const cells=x=>x.trim().replace(/^\||\|$/g,'').split(/(?<!\\)\|/).map(c=>fmt(c.trim().replaceAll('\\|','|')));
      const head=cells(l);i++;const body=[];while(i<lines.length&&lines[i].startsWith('|'))body.push(cells(lines[i++]));
      out.push('<div class="table-scroll"><table><thead><tr>'+head.map(c=>'<th scope="col">'+c+'</th>').join('')+'</tr></thead><tbody>'+body.map(r=>'<tr>'+r.map(c=>'<td>'+c+'</td>').join('')+'</tr>').join('')+'</tbody></table></div>');continue;}
    const p=[l];while(i<lines.length&&lines[i].trim()&&!/^(?:#|```|[-*] |\|)/.test(lines[i]))p.push(lines[i++]);
    out.push('<p>'+fmt(p.join(' '))+'</p>');
  }
  return out.join('\n');
}
export async function renderReferences(source,stage){
  for(const [locale,names] of Object.entries(labels)){
    const prefix=locale==='en'?'':'pt-br/', docs=join(stage,'docs',prefix);
    const template=await readFile(join(docs,'agents/index.html'),'utf8');
    for(const [i,key] of routes.entries()){
      const route='/mikasa/docs/'+prefix+key+'/';
      const alternate='/mikasa/docs/'+(prefix?'':'pt-br/')+key+'/';
      const md=await readFile(join(source,'..','docs',locale,key+'.md'),'utf8');
      const article=markdown(md,locale);
      let html=template.replace(/<article class="prose">[\s\S]*?<\/article>/,()=>'<article class="prose">'+article+'</article>')
        .replace(/<title>[\s\S]*?<\/title>/,'<title>'+names[i]+' | Mikasa</title>')
        .replace(/(<meta name="description" content=")[^"]*/,'$1'+names[i]+' · Mikasa &amp; Astra')
        .replace(/(<link rel="canonical" href=")[^"]+/,'$1https://liy77.github.io'+route)
        .replace(/(<(?:a|link)\b[^>]*hreflang="([^"]+)"[^>]*href=")[^"]+/g,(_,s,lang)=>s+(lang.toLowerCase()===locale?route:alternate))
        .replace(/(<a\b[^>]*href="[^"]*agents\/") aria-current="page"/g,'$1');
      html=html.replace('data-reference-nav href="'+route+'"','data-reference-nav aria-current="page" href="'+route+'"');
      await mkdir(join(docs,key),{recursive:true});await writeFile(join(docs,key,'index.html'),html);
    }
  }
}
