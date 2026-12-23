// Generate the bilingual source index; no compiler, network or package install needed.
import {readFileSync, writeFileSync, readdirSync, existsSync} from 'node:fs';
import {dirname, resolve, relative} from 'node:path';
import {fileURLToPath} from 'node:url';
import assert from 'node:assert/strict';
const root=resolve(dirname(fileURLToPath(import.meta.url)), '..');
const read=p=>readFileSync(resolve(root,p),'utf8');
const url='https://github.com/liy77/mikasa/blob/main/';
const words=s=>[...s.matchAll(/"([\w]+)"/g)].map(m=>m[1]);
const loader=read('crates/astra-vm/src/loader.rs');
const portable=read('crates/mikasa-syntax/src/portable_data.rs');
const parser=read('crates/mikasa-parser/src/parser/mod.rs');
const modules=[];
const add=(name,files,guide,en,pt,filter=()=>true,methods=false)=>modules.push({name,files:files.split(' '),guide,en,pt,filter,methods});
const data='stdlib-data-io', util='astra-utilities', checked='astra-safety';
add('mika','cstd.mika',checked,'Console, environment, time, string conversions and processes. Use mika in new imports; cstd is its deprecated alias. The ordinary VM mixes interpreted definitions with host operations.','Console, ambiente, tempo, conversão de strings e processos. Prefira mika: cstd é o nome antigo. Na VM comum há definições interpretadas e operações do host.');
add('fs','fs.mika fs_portable.rs','portable-files','File and directory operations. The bounded functions report errors in Result; read does not distinguish failure from an empty file. Rust and ordinary VM provide host paths; do not treat this as direct AOT or JIT filesystem access.','Operações de arquivo e diretório. As funções limitadas usam Result; read não distingue erro de arquivo vazio. Rust e VM comum acessam o host; isso não habilita arquivos em AOT direto nem JIT.');
add('time','time.mika',checked,'Use Unix time for timestamps and mono_ms for durations. Sleep blocks. VM tests may provide a virtual clock instead of the OS clock.','Use tempo Unix para datas e mono_ms para durações. Sleep bloqueia. Testes da VM podem substituir o relógio do sistema por um virtual.');
add('net','net.mika',checked,'TCP/UDP helpers use host networking; addr is host:port. Not an authorization to use sockets on a checked or freestanding route.','Funções TCP/UDP usam a rede do host; addr é host:porta. Isso não habilita sockets em execução verificada ou independente.');
add('http','http.mika','astra-guarded-http','Blocking HTTP client in generated Rust. Inspect Response.status and Response.ok before consuming the body. An http import is not the restricted http_guarded API.','Cliente HTTP bloqueante no Rust gerado. Confira Response.status e Response.ok antes de usar o corpo. Importar http não seleciona a API restrita http_guarded.',undefined,true);
add('url','url.mika',data,'URL parsing and encoding helpers. Encoding a string does not send a request.','Funções para analisar e codificar URLs. Codificar um texto não envia uma requisição.');
add('ws','ws.mika',checked,'Plaintext ws:// client. request returns the first text reply; send sends one frame and closes. This module does not support wss://.','Cliente ws:// sem TLS. request retorna a primeira resposta de texto; send envia um quadro e fecha. O módulo não oferece wss://.');
add('json','json.mika json_checked.rs',data,'Use decode + lookup for typed JSON Pointer access. Ok(None) is a missing path, not JSON null. Older string/dotted-path helpers have different error behavior. The checked and JIT subsets do not inherit all ordinary VM operations.','Use decode + lookup para consultar por JSON Pointer. Ok(None) é caminho ausente, não null. Os auxiliares antigos de strings e caminhos com ponto tratam erros de outra forma. As rotas verificadas e JIT não herdam todas as operações da VM comum.');
add('csv_text','csv_text.rs',data,'Parse CSV in memory into rows and fields, stringify a table or normalize text. Quoted fields are not a plain split on commas. Hosted and direct streaming interfaces have different contracts.','Leia CSV em memória como linhas e campos, serialize a tabela ou normalize texto. Campos entre aspas não equivalem a dividir por vírgula. As interfaces de host e streaming têm contratos diferentes.');
add('kv','kv_store.rs','mikasa-kv','Persistent local UTF-8 key/value storage, not SQL. get returns None for a missing key. put_many batches changes to one snapshot. Generated Rust and ordinary VM; not direct AOT or JIT.','Banco persistente local de chaves e valores UTF-8, sem SQL. get retorna None se a chave não existe. put_many reúne alterações em um snapshot. Rust gerado e VM comum; não AOT direto ou JIT.');
add('text_data','text_data.rs','text-data','Unicode scalar slicing, UTF-8 byte conversion and stable deduplication. Scalar indices and byte offsets are not interchangeable. Consult the profile restrictions before calling from JIT or AOT.','Recorte por escalares Unicode, conversão de bytes UTF-8 e deduplicação estável. Índices de escalares não são offsets de bytes. Confira as limitações do perfil JIT ou AOT.');
add('crypto','crypto.mika',data,'Encoding, digests and message authentication. These are source declarations, not a cross-backend provider guarantee.','Codificação, resumos e autenticação de mensagens. As declarações não garantem um provedor em todos os backends.');
add('pqc','pqc.rs','pqc-quickstart','Provider interfaces; use the guide for typed handles and allowed execution profiles. Ordinary source VM and generated Rust are distinct from explicitly authorized hosted profiles.','Interfaces do provedor; consulte os tipos e perfis permitidos no guia. VM comum e Rust gerado são diferentes dos perfis com host e autorização explícita.');
add('reflect','reflect.mika',checked,'Inspect structured values and named fields. Methods are grouped by receiver or trait. Repeated implementations of the same trait contract are not separate public methods.','Inspecione valores estruturados e campos nomeados. Métodos ficam identificados por tipo ou trait. Implementações repetidas do mesmo contrato não são métodos públicos distintos.',undefined,true);
add('zlib_bytes','zlib_bytes.rs','astra-portable-zlib','VM and generated Rust byte-vector API. Set a decompression limit; gzip and raw DEFLATE are not accepted. Linux native zlib uses buffer offsets instead of vectors.','API de vetores de bytes da VM e do Rust gerado. Defina um limite de descompressão; gzip e DEFLATE cru não são aceitos. O zlib nativo de Linux usa offsets de buffers.');
const pExports=words(portable.match(/const EXPORTS:[^=]+=\s*&\[([^\]]+)/)[1]);
add('portable_data','portable_data.mika',data,'Named imports shared by Rust, VM, AOT and feature-enabled JIT. Text, CSV and relative-path checks are bounded and independent of a filesystem.','Imports nomeados compartilhados por Rust, VM, AOT e JIT habilitado. Operações limitadas em texto, CSV e caminhos relativos não dependem de sistema de arquivos.',n=>pExports.includes(n));
const utilities=[
['grep','Literal line selection; optionally ignore case or invert. Not regular expressions.','Seleção literal de linhas; pode ignorar maiúsculas ou inverter. Não usa regex.'],
['awk','Select one column per record. Column zero is the full line; missing fields yield empty strings. Not an awk interpreter.','Selecione uma coluna por registro. Zero devolve a linha inteira; campos ausentes viram strings vazias. Não interpreta programas awk.'],
['fd','Search regular filenames by literal substring; fd_all includes dot-prefixed names.','Busque nomes de arquivos regulares por trecho literal; fd_all inclui nomes iniciados por ponto.'],
['du','Sum logical regular-file bytes, not allocated disk blocks.','Some bytes lógicos de arquivos regulares, não blocos alocados em disco.'],
['jq','Return compact fragments for the supported selectors. jq_raw unquotes strings. The standalone astra jq command has its own contract.','Retorne fragmentos compactos para os seletores aceitos. jq_raw remove aspas das strings. O comando astra jq tem contrato próprio.']];
for(const [name,en,pt] of utilities)add(name,name+'.mika',util,'Ordinary VM source/artifact. '+en,'VM comum, em fonte ou artefato. '+pt);
const nativeDesc={csv:['astra-csv','Rewrite a CSV stream with an explicit size ceiling.','Reescreva um fluxo CSV com limite explícito de tamanho.'],native_base64:['mikasa-native-base64','Encode/decode stdin to stdout.','Codifique ou decodifique da entrada padrão para a saída padrão.'],zlib:['astra-native-zlib','Pass byte-bank offsets and output capacity, not pointers or vectors.','Passe offsets do banco de bytes e capacidade de saída, não ponteiros ou vetores.']};
for(const [,name,file,list] of loader.matchAll(/name: "(\w+)",\s*label: "bundled std\/(native\/[^"]+)",\s*source:[^\n]+\n\s*exports: &\[([^\]]+)\]/g)){
 const [g,en,pt]=nativeDesc[name], names=words(list); add(name,file,g,'Direct native Linux x86-64 only. '+en,'Somente nativo direto Linux x86-64. '+pt,n=>names.includes(n));
}
add('std/utf8.mika','utf8.mika','portable-utf8-map','File import. Validate byte boundaries before slicing or interpreting UTF-8. Mutable buffer support depends on the backend.','Importação por arquivo. Valide limites de bytes antes de recortar ou interpretar UTF-8. Buffers mutáveis dependem do backend.');
add('std/bounded_map.mika','bounded_map.mika','portable-utf8-map','File import: an insertion-ordered association list. Compiler-provided map operations are documented in the guide, not declared in this file.','Importação por arquivo: lista associativa ordenada por inserção. As operações fornecidas pelo compilador estão no guia, não neste arquivo.');
add('std/portable_csv_table.mika','portable_csv_table.mika',data,'File import. Tables and cells are byte-oriented vectors. Use the status-bearing parse, edit and stringify operations. The listing includes top-level helpers, not a named-module allowlist.','Importação por arquivo. Tabelas e células são vetores de bytes. Use parse, edição e serialização com verificação de resultado. A lista inclui auxiliares do arquivo, não exports de um módulo nomeado.');
add('std/portable_json.mika','portable_json.mika',data,'File import. Parse bounded JSON atoms, not arbitrary nested documents. The listing includes file helpers.','Importação por arquivo. Analisa átomos JSON limitados, não documentos aninhados arbitrários. A lista inclui auxiliares do arquivo.');
add('std/portable_json_document.mika','portable_json_document.mika',data,'File import. Use portable_json_locate for a bounded JSON Pointer query. Internal pj_doc_ parser steps are not recommended entry points.','Importação por arquivo. Use portable_json_locate para consultas limitadas por JSON Pointer. As etapas pj_doc_ são internas ao analisador.',n=>!n.startsWith('pj_doc_'));
const internal={'walk.mika':'shared VM implementation for fd/du','path_lookup.rs':'internal mika::which implementation','text_data_native.mika':'direct native adapter for text_data','csv_text_native.mika':'native CSV adapter','import.mika':'unsafe dynamic-library example, not a registered named standard module'};
function files(dir){return readdirSync(resolve(root,dir),{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(dir+'/'+e.name):[dir+'/'+e.name]);}
const tracked=modules.flatMap(m=>m.files).concat(Object.keys(internal)).sort();
assert.deepEqual(tracked,files('std').filter(x=>/\.(rs|mika)$/.test(x)).map(x=>x.slice(4)).sort(),'New std source: classify it explicitly');
for(const [,name] of parser.matchAll(/^\s*"([\w]+)" => Some\(\((?:[A-Z_]+|""), (?:[A-Z_]+|"")\)\)/gm))assert(modules.some(m=>m.name===name),'Missing registered Rust module: '+name);
function declarations(m){const out=[]; for(const f of m.files){
 const lines=read('std/'+f).split('\n');let owner='';
 for(let i=0;i<lines.length;i++){const line=lines[i];
 if(/^\S/.test(line)&&!line.startsWith('//')) owner=(line.match(/^(impl(?:<[^>]+>)?|trait)\s+(.+?)\s*\{/)||[])[2]||'';
 const mik=f.endsWith('.mika');if(mik?!/^\s*(?:public )?(?:unsafe )?(?:func(?:<|\s)|type )/.test(line):!/^\s*pub fn /.test(line))continue;
 if(mik&&line.startsWith(' ')&&(!m.methods||!owner||owner.includes(' for ')))continue;
 const start=i;let sig=line.trim();while(!sig.includes(')')&&sig.includes('(')&&i+1<lines.length)sig+=' '+lines[++i].trim();
 sig=sig.split('{')[0].trim().replace(/,\s*\)/g,')');
 const name=(sig.match(/([A-Za-z_]\w*)(?:<[^<>]*>)?\(/)||[])[1]||(sig.match(/^type (\w+)/)||[])[1];assert(name,'Unrecognized declaration: '+sig);
 if(!m.filter(name))continue;
 out.push({f,start:start+1,sig,owner:mik&&line.startsWith(' ')?owner:''});
 }}
 assert(out.length,m.name);return out;}
const opts=process.argv.slice(2);assert(opts.length===0||opts.join(' ')==='--check','Usage: node scripts/stdlib-reference.mjs [--check]');
const entries=modules.map(m=>({...m,defs:declarations(m)}));
for(const lang of ['en','pt-br']){const pt=lang==='pt-br', t=(a,b)=>pt?b:a;
 const lines=['# '+t('Standard library function reference','Referência de funções da biblioteca padrão'),'',
 t('Choose the module first, then check its backend. Each signature links to its declaration; Rust bridge signatures are labeled Rust and are not Mikasa syntax.','Escolha o módulo e depois confira o backend. Cada assinatura aponta à declaração; assinaturas da ponte Rust são identificadas e não são sintaxe Mikasa.'),'',
 '## '+t('Import and run','Como importar e executar'),'','```mika','import { portable_scalar_count } from portable_data','','func main() {','    match portable_scalar_count("café") {','        Ok(count) => { println(count) },','        Err(code) => { println(code) },','    }','}','```','',
 t('The example counts four Unicode scalars, not five UTF-8 bytes. Named imports such as portable_data differ from a quoted relative file import. Source declarations below retain their original spelling, including legacy return syntax.','O exemplo conta quatro escalares Unicode, não cinco bytes UTF-8. Imports nomeados como portable_data são diferentes de imports de arquivos com caminho relativo entre aspas. As declarações abaixo preservam a grafia original, inclusive a sintaxe antiga de retorno.'),'',
 '## '+t('Pick the execution route','Escolha a rota de execução'),'',
 t('Rust transpilation can link host crates. The ordinary Astra VM can dispatch host functions; checked VM artifacts have narrower rules. Direct AOT emits a target program; a hosted AOT profile is not freestanding. Optional JIT compiles a checked subset. A declaration, parse success or artifact emission is not proof that a call runs on every route.','A transpilação Rust pode vincular crates do host. A VM comum do Astra pode chamar funções do host; artefatos verificados têm regras mais restritas. O AOT direto emite um programa para o alvo; um perfil AOT com host não é independente. O JIT opcional compila um subconjunto verificado. Declaração, parse ou emissão de artefato não provam execução em todas as rotas.'),''];
 const guide=(g,label)=>{const path='docs/'+lang+'/'+g+'.md';assert(existsSync(resolve(root,path)),path);return '['+label+']('+url+path+')'};
 for(const [g,en,p] of [[data,'Data and hosted profile compatibility matrix','Matriz de dados e perfis com host'],['checked-programs','Checked VM guarantees','Garantias da VM verificada'],['astra-jit','Optional JIT and limits','JIT opcional e limitações'],['astra-guarded-http','HTTP with explicit grants','HTTP com permissões explícitas'],['portable-files','Bounded file access and errors','Acesso a arquivos com limites e erros']])lines.push('- '+guide(g,t(en,p)));
 lines.push('','## '+t('Module index','Índice de módulos'),'');
 for(const m of entries) lines.push('- ['+m.name+'](#'+m.name.replace(/[^a-z0-9_-]/g,'')+')');
 lines.push('');
 for(const m of entries){lines.push('## '+m.name,'',t(m.en,m.pt),'',guide(m.guide,t('Guide and limitations','Guia e limitações')),'');
 for(const {f,start,sig,owner} of m.defs)lines.push('- '+(owner?'`'+owner+'`: ':'')+(f.endsWith('.rs')?'Rust: ':'')+'[`'+sig+'`]('+url+'std/'+f+'#L'+start+')');
 lines.push('');}
 lines.push('## '+t('Scope and regeneration','Escopo e regeneração'),'',
 t('This index covers the public functions and methods declared by the bundled source modules listed above plus the identified file-import APIs. It is not an inventory of compiler intrinsics, VM dispatcher-only primitives, Rust dependencies, GUI toolkit methods or every hosted profile. Internal adapters, test functions and private loader helpers are not public imports.','Este índice cobre funções e métodos públicos declarados pelos módulos distribuídos acima e as APIs indicadas para importação por arquivo. Não é um inventário de intrínsecos do compilador, primitivas exclusivas do despachante da VM, dependências Rust, métodos de GUI nem de cada perfil com host. Adaptadores internos, funções de teste e auxiliares privados do carregador não são imports públicos.'),'','```sh','node scripts/stdlib-reference.mjs --check','node scripts/stdlib-reference.mjs','```','');
 const result=lines.join('\n'),path='docs/'+lang+'/stdlib-reference.md'; if(opts.length){assert.equal(read(path)===result,true,'Stale reference: '+path);}else writeFileSync(resolve(root,path),result);
}
console.log(entries.length+' modules / '+entries.reduce((n,m)=>n+m.defs.length,0)+' declarations; PT-BR and EN '+(opts.length?'checked':'generated'));
