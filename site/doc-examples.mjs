import {createHash} from 'node:crypto';
import {readFile,writeFile} from 'node:fs/promises';
import {join} from 'node:path';

const escape=text=>String(text).replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'})[c]);
const decode=text=>text.replace(/&(#x[0-9a-f]+|#\d+|amp|lt|gt|quot|apos);/gi,(_,v)=>{
  if(v.startsWith('#'))return String.fromCodePoint(v[1].toLowerCase()==='x'?parseInt(v.slice(2),16):Number(v.slice(1)));
  return ({amp:'&',lt:'<',gt:'>',quot:'"',apos:"'"})[v.toLowerCase()];
});
const digest=text=>createHash('sha256').update(text.replace(/\r\n/g,'\n').replace(/\n$/,'')).digest('hex');
const icon='<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="3" y="5" width="18" height="14" rx="3"/><path d="m7 9 3 3-3 3m6 0h4"/></svg>';
const check='<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m5 12 4 4 10-10"/></svg>';

function outputPanel(record,version){
  const pt=record.locale==='pt-br',t=(en,br)=>pt?br:en;
  const backend=record.backend==='native'?t('Native AOT','AOT nativo'):'VM';
  const status=t('Exit code','Código de saída')+': '+record.exitCode;
  const output=(name,value)=>'<div class="doc-example-stream"><span class="doc-example-label">'+escape(name)+'</span><pre><code data-lang="text">'+escape(value)+'</code></pre></div>';
  return '<details class="doc-example" data-doc-example="'+escape(record.id)+'" data-example-mode="recorded"><summary class="doc-example-summary">'+icon+
   '<span class="doc-example-action">'+t('Show recorded output','Ver saída registrada')+'</span><span class="doc-example-badge">'+escape(backend)+'</span><span class="docs-chevron" aria-hidden="true"></span></summary>'+
   '<div class="doc-example-body"><p class="doc-example-note">'+t('Recorded from the real CLI. This button reveals captured output; it does not execute code in the browser.','Saída registrada pela CLI real. Este botão revela o resultado gravado; não executa código no navegador.')+'</p>'+
   '<div class="doc-example-command"><span class="doc-example-label">'+t('Reproduce locally','Reproduza localmente')+'</span><pre><code data-lang="shell">'+escape(record.command)+'</code></pre>'+
   '<span class="doc-example-files">'+t('Files: ','Arquivos: ')+escape(record.files.join(', '))+'</span></div>'+
   output('stdout',record.stdout||t('(empty)','(vazio)'))+
   (record.stderr?output('stderr',record.stderr):'')+
   '<div class="doc-example-footer"><span class="doc-example-exit">'+check+escape(status)+'</span><span>'+escape(version.split('\n')[0])+'</span></div>'+
   (record.verifiedAlso?.includes('vm')?'<p class="doc-example-note">'+t('Same stdout, stderr and exit code verified with the VM.','Mesmos stdout, stderr e código de saída verificados com a VM.')+'</p><pre><code data-lang="shell">mikasa run --backend vm --no-services main.mika</code></pre>':'')+
   '</div></details>';
}

/** Match exact already-authored code, not page position or arbitrary snippets.
 * If a receipt becomes stale we fail publication rather than show wrong output.
 */
export function annotateRecordedExamples(html,records,version){
  const blocks=[...html.matchAll(/<pre\b[^>]*>\s*<code\b[^>]*\bdata-lang=["']mikasa["'][^>]*>([\s\S]*?)<\/code>\s*<\/pre>/gi)];
  const inserts=[];
  for(const record of records){
    const hashes=record.sourceHashes;
    const matches=[];
    for(let index=0;index<=blocks.length-hashes.length;index++){
      if(hashes.every((hash,offset)=>digest(decode(blocks[index+offset][1]))===hash))matches.push(index);
    }
    if(matches.length!==1)throw Error('Missing or ambiguous recorded example '+record.id+' ('+record.locale+')');
    const first=blocks[matches[0]],last=blocks[matches[0]+hashes.length-1];
    const panel=outputPanel(record,version);
    if(!record.page)inserts.push([first.index,last.index+last[0].length,'<div class="doc-example-home">'+html.slice(first.index,last.index+last[0].length)+panel+'</div>']);
    else inserts.push([last.index+last[0].length,last.index+last[0].length,panel]);
  }
  inserts.sort((a,b)=>b[0]-a[0]);
  for(const [from,to,markup] of inserts)html=html.slice(0,from)+markup+html.slice(to);
  return html.replace('</head>','<link rel="stylesheet" href="/mikasa/assets/doc-examples.css">\n</head>');
}
export async function renderRecordedExamples(source,stage){
  const data=JSON.parse(await readFile(join(source,'doc-examples.json'),'utf8'));
  const byPath=new Map();
  for(const record of data.examples){
    const path=record.page?join(stage,'docs',...(record.locale==='pt-br'?['pt-br']:[]),record.page,'index.html'):join(stage,'index.html');
    if(!byPath.has(path))byPath.set(path,[]);
    byPath.get(path).push(record);
  }
  for(const [path,records] of byPath){
    const html=await readFile(path,'utf8');
    await writeFile(path,annotateRecordedExamples(html,records,data.toolchainVersion));
  }
}
