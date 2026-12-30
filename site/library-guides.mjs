// Individual library routes. The canonical legacy API lists remain in
// docs/{en,pt-br}/stdlib-reference.md so reference pages cannot drift.
const groups = [
  {id:'network', en:'Network and protocols', pt:'Rede e protocolos'},
  {id:'system', en:'I/O and system', pt:'I/O e sistema'},
  {id:'language', en:'Language and concurrency', pt:'Linguagem e concorrência'},
  {id:'numeric', en:'Numbers and collections', pt:'Números e coleções'},
  {id:'data', en:'Data and encoding', pt:'Dados e codificação'},
  {id:'security', en:'Cryptography', pt:'Criptografia'},
  {id:'utilities', en:'Utilities and file modules', pt:'Utilitários e módulos de arquivo'},
];
export const libraryGroups=groups;
const native=(key,file,en,pt,group,module,options={})=>({key,file,en,pt,group,module,library:true,...options});
const legacy=(module,en,pt,group,options={})=>{
  const names={mika:'@std',net:'@net_legacy',http:'@http_legacy',native_base64:'@base64',ws:'@ws_legacy'};
  if(!module.startsWith('std/')&&!['dbg','derives'].includes(module)){
    const name=names[module]||'@'+module;
    en=en.replace(/^.*? [—–-] /,name+' — ');
    pt=pt.replace(/^.*? [—–-] /,name+' — ');
  }
  const slug=module.replace(/^std\//,'').replace(/\.mika$/,'').replaceAll('_','-');
  return {key:'lib-'+slug,file:'library-module-'+slug+'.md',module,en,pt,group,library:true,section:module,...options};
};
const example=(path,details)=>({example:path,...details});
const demo=(body,name)=>({demo:body,example:name});
export const nativeLibraryGuides=[
 native("native-js","native-js.md","JavaScript integration (@js)","Integração JavaScript (@js)","system","native_js",{gateway:false}),
 native("native-ai","native-ai.md","AI model clients (@ai)","Clientes de modelos de IA (@ai)","network","native_ai",{gateway:false}),
 native('native-fs-classes','native-fs-classes.md','Filesystem classes (@fs)','Classes de filesystem (@fs)','system','fs_classes',{gateway:false}),
 native('quic','native_services_quic.md','QUIC (@quic)','QUIC (@quic)','network','native_quic'),
 native('native-quic-classes','native-quic-classes.md','QUIC endpoint and stream classes','Classes de endpoints e streams QUIC','network','native_quic_classes',{gateway:false}),
 native('mqtt','native_services_mqtt.md','MQTT (@mqtt)','MQTT (@mqtt)','network','native_mqtt'),
 native('ws','native_services_ws.md','WebSocket / WSS (@ws)','WebSocket / WSS (@ws)','network','native_ws'),
 native('pubsub','native_services_pubsub.md','Topic publish/subscribe (@pubsub)','Publicação e assinatura de tópicos (@pubsub)','network','native_pubsub'),
 native('native-events','native-events.md','Event emitters (@events)','Emissores e assinaturas de eventos (@events)','language','native_events'),
 native('async','native_services_tasks.md','Async / await, tasks and promises (@async)','Async / await, tarefas e promises (@async)','language','native_tasks'),
 native('tcp','native_services_tcp.md','TCP sockets (@tcp)','Sockets TCP (@tcp)','network','tcp'),
 native('udp','native_services_udp.md','UDP sockets (@udp)','Sockets UDP (@udp)','network','udp'),
 native('tls','native_services_tls.md','TLS (@tls)','TLS (@tls)','network','native_tls'),
 native('native-tls-classes','native-tls-classes.md','TLS configuration, listener and stream classes','Classes de configuração, listener e stream TLS','network','native_tls_classes',{gateway:false}),
 native('native-http','native_services_http.md','HTTP / HTTPS (@http)','HTTP / HTTPS (@http)','network','native_http'),
 native('native-http-classes','native-http-classes.md','HTTP request and response classes','Classes de requisição e resposta HTTP','network','native_http_classes',{gateway:false}),
 native('http-guarded','astra-guarded-http.md','Guarded HTTP (@http_guarded)','HTTP restrito (@http_guarded)','network','http_guarded',{gateway:false}),
 native('native-net','native_services_net.md','Sockets and DNS (@net)','Sockets e DNS (@net)','network','native_net'),
 native('native-io','native_services_io.md','Native I/O (@io)','I/O nativo (@io)','system','native_io'),
 native('container','native-container.md','Docker / Podman containers (@container)','Contêineres Docker / Podman (@container)','system','native_container',{gateway:false}),
 native('native-path','native-path.md','Lexical paths (@path)','Caminhos lexicais (@path)','system','native_path',{gateway:false}),
 native('native-shared-int','native-shared-int.md','Managed integer ownership (@borrow, @rc, @cell)','Inteiros gerenciados e empréstimos (@borrow, @rc, @cell)','system','native_shared_int',{gateway:false}),
 native('native-system','native_services_system.md','System and clocks (@system)','Sistema e relógios (@system)','system','native_system'),
 native('native-cpu','native-cpu.md','CPU information and affinity (@cpu)','Informações e afinidade de CPU (@cpu)','system','native_cpu'),
 native('native-c-ffi','native-c-ffi.md','C ABI types and scalar FFI (@c)','Tipos ABI C e FFI escalar (@c)','system','native_c',{gateway:false}),
 native('native-gpu','native_services_gpu.md','GPU devices and compute (@gpu)','Dispositivos GPU e computação (@gpu)','system','native_gpu'),
 native('native-schema','native-schema.md','JSON schema validation (@schema / @zod)','Validação de schemas JSON (@schema / @zod)','data','native_schema',{gateway:false}),
 native('native-effect','native-effect.md','Explicit effects (@effect)','Efeitos explícitos (@effect)','language','native_effect',{gateway:false}),
 native('native-pdf','native-pdf.md','PDF documents (@pdf)','Documentos PDF (@pdf)','data','native_pdf'),
 native('native-browser','native-browser.md','Browser automation (@browser)','Automação de navegador (@browser)','system','native_browser',{gateway:false}),
 native('native-image','native-image.md','Image manipulation (@image)','Manipulação de imagens (@image)','data','native_image'),
 native('native-process','native-process.md','Commands and child processes (@process / @command)','Comandos e processos filhos (@process / @command)','system','native_process',{gateway:false}),
 native('native-terminal','native-terminal.md','Terminal and ANSI controls (@terminal)','Terminal e controles ANSI (@terminal)','system','native_terminal',{gateway:false}),
 native('native-uikit','native-uikit.md','@uikit — UI and native desktop host','@uikit — Interface e host desktop nativo','system','native_uikit',{gateway:false}),
 native('native-buffer','native_services_buffer.md','Byte buffer (@buffer)','Buffer de bytes (@buffer)','data','native_buffer'),
 native('native-data','native_services_data.md','Binary data and crypto (@data)','Dados binários e crypto (@data)','data','native_data'),
 native('zlib-fast','native_services_zlib_fast.md','Fast zlib / gzip / DEFLATE (@zlib_fast)','zlib / gzip / DEFLATE rápidos (@zlib_fast)','data','native_zlib_fast'),
 native('zip','native_services_zip.md','ZIP archives (@zip)','Arquivos ZIP (@zip)','data','native_zip'),
 native('native-math','native-math.md','Numerical kernels (@math)','Operações matemáticas (@math)','numeric','native_math',{groupedSignatures:true}),
 native('native-formats','native-formats.md','Shared document API (@formats)','API de documentos compartilhada (@formats)','data','native_formats'),
 native('native-easy-formats','native-easy-formats.md','Managed Document class','Classe Document gerenciada','data','document_objects',{sharedApi:'native-formats.md',gateway:false}),
 native('native-json-documents','native-json-documents.md','JSON documents (@json / @json_native)','Documentos JSON (@json / @json_native)','data','json_native',{sharedApi:'native-formats.md'}),
 native('native-toml-documents','native-toml-documents.md','TOML documents (@toml)','Documentos TOML (@toml)','data','toml',{sharedApi:'native-formats.md'}),
 native('native-kson-documents','native-kson-documents.md','KSON documents (@kson)','Documentos KSON (@kson)','data','kson',{sharedApi:'native-formats.md'}),
 native('native-xml-documents','native-xml-documents.md','XML documents (@xml)','Documentos XML (@xml)','data','xml',{sharedApi:'native-formats.md'}),
 native('metaprogramming','metaprogramming.md','Compile-time metaprogramming','Metaprogramação em tempo de compilação','language','metaprogramming',{gateway:false}),
 native('macros','macros.md','Declarative macros','Macros declarativas','language','macros'),
 native('native-reflect','native_reflect.md','Checked record reflection (@reflect)','Reflexão verificada de registros (@reflect)','language','native_reflect',{gateway:false}),
];
const n='examples/mikasa/native-collections-bits.mika';
const p='examples/mikasa/portable-math.mika';
// Keep beginner snippets small. The comprehensive witness is linked, not
// embedded on every individual module page.
const quickPortable=(body, example='examples/mikasa/portable-std.mika')=>({
 demo:body,example,manual:'portable-std.md',manualLinkOnly:true,quickstartFirst:true,conformanceExample:true
});
export const legacyLibraryGuides=[
 legacy('dbg','dbg — Debug values','dbg — Depuração','language',{manual:'debugging-library.md',demo:'func main() {\n    println(dbg(42))\n}'}),
 legacy('atomic','atomic — Atomics','atomic — Atômicos','language',example('examples/native/atomic_bank.mika',{manual:'concurrency.md',manualSection:'atomic'})),
 legacy('sync','sync — Synchronization','sync — Sincronização','language',example('examples/native/sync-owners.mika',{manual:'concurrency.md',manualSection:'sync'})),
 legacy('cmp','cmp — Comparisons','cmp — Comparações','numeric',demo('import { min, max, compare } from @cmp\nfunc main() {\n    println(min(3,7))\n    println(max(3,7))\n    println(compare(3,7))\n}',p)),
 legacy('num','num — Checked arithmetic','num — Aritmética verificada','numeric',demo('import { saturating_add } from @num\nfunc main() {\n    println(saturating_add(9223372036854775807,1))\n}',p)),
 legacy('asm','asm — Assembly and WebAssembly','asm — Assembly e WebAssembly','language',demo("import { assemble_x64, assemble_wasm } from @asm\n\nfunc main() {\n    match assemble_x64(\"mov eax, 7; add eax, 35; ret\") {\n        Ok(bytes) => {\n            n = bytes.len()\n            for i in 0..(n as i64) { println(bytes[i as usize]) }\n        }\n        Err(code) => { println(0 - code) }\n    }\n    match assemble_wasm(\"i32.const 7 i32.const 35 i32.add\") {\n        Ok(module_bytes) => {\n            count = module_bytes.len()\n            for i in 0..(count as i64) { println(module_bytes[i as usize]) }\n        }\n        Err(code) => { println(0 - code) }\n    }\n}",'examples/native/assembly.mika')),
 legacy('bits','bits — Bit operations','bits — Operações de bits','numeric',demo('import { count_ones, is_power_of_two } from @bits\nfunc main() {\n    println(count_ones(7))\n    println(is_power_of_two(8))\n}',n)),
 legacy('collections','collections — Vector algorithms','collections — Algoritmos de vetores','numeric',demo('import { sort_unstable_ints } from @collections\nfunc main() {\n    values = sort_unstable_ints([3,1,2])\n    println(values[0])\n}',n)),
 legacy('generic_collections','generic_collections — Maps, sets, queues','generic_collections — Mapas, conjuntos, filas','numeric',{demo:"import { hashset_int_new, hashset_int_insert, hashset_int_contains } from @generic_collections\nfunc main() {\n    mut seen = hashset_int_new()\n    seen = hashset_int_insert(seen,7)\n    println(hashset_int_contains(&seen,7))\n}",example:'examples/native/generic_collections.mika',manual:'native-collections.md',manualLinkOnly:true,quickstartFirst:true,conformanceExample:true}),
 legacy('iter','iter — Vector queries','iter — Consultas de vetores','numeric',demo('import { count } from @iter\nfunc main() {\n    values = [1,2,1]\n    println(count(&values,1))\n}',n)),
 legacy('convert','convert — Range conversions','convert — Conversões de faixa','numeric',demo('import { bool_to_int } from @convert\nfunc main() {\n    println(bool_to_int(true))\n}',p)),
 legacy('array','array — Fixed-length values','array — Valores de comprimento fixo','numeric',quickPortable("import { Array } from @array\nfunc main() {\n    values = Array::repeat(7,3)\n    println(values[2])\n}")),
 legacy('vec','vec — Checked vector operations','vec — Operações verificadas em vetores','numeric',quickPortable("import { IntVec } from @vec\nfunc main() {\n    values: Vec<int> = [1,2,3]\n    println(IntVec::get_or(&values,1,0))\n    println(IntVec::get_or(&values,9,0))\n}")),
 legacy('option','option — Typed optional helpers','option — Opcionais tipados','language',quickPortable("import { option_nonzero_int } from @option\nfunc main() {\n    match option_nonzero_int(5) {\n        Some(v) => println(v),\n        None => println(0),\n    }\n}")),
 legacy('result','result — Typed result helpers','result — Resultados tipados','language',quickPortable("import { result_require_range } from @result\nfunc main() {\n    match result_require_range(5,0,10,42) {\n        Ok(v) => println(v),\n        Err(e) => println(e),\n    }\n}")),
 legacy('default','default — Explicit value defaults','default — Valores padrão explícitos','language',quickPortable("import { default_int, default_bool } from @default\nfunc main() {\n    println(default_int())\n    println(default_bool())\n}")),
 legacy('ops','ops — Checked arithmetic operators','ops — Operadores aritméticos verificados','numeric',quickPortable("import { ops_floor_div } from @ops\nfunc main() {\n    match ops_floor_div(-7,3) {\n        Ok(v) => println(v),\n        Err(e) => println(e),\n    }\n}")),
 legacy('fmt','fmt — Native number and text formatting','fmt — Formatação nativa de números e texto','language',quickPortable("import { Fmt } from @fmt\nimport { utf8_from_bytes } from @text_data\nfunc main() {\n    bytes = Fmt::grouped(1234567)\n    println(utf8_from_bytes(bytes).unwrap())\n}", 'examples/mikasa/fmt-showcase.mika')),
 legacy('primitive','primitive — Scalar primitive helpers','primitive — Operações escalares primitivas','numeric',quickPortable("import { int_max, int_signum } from @primitive\nfunc main() {\n    println(int_max())\n    println(int_signum(-7))\n}", 'examples/mikasa/portable-scalar.mika')),
 legacy('error','error — Explicit error codes','error — Códigos de erro explícitos','language',quickPortable("import { error_from_status } from @error\nfunc main() {\n    match error_from_status(0,42) {\n        Ok(v) => println(v),\n        Err(e) => println(e),\n    }\n}", 'examples/mikasa/portable-scalar.mika')),
 legacy('panic','panic — Checked fatal assertions','panic — Asserções fatais verificadas','language',quickPortable("import { panic_assert } from @panic\nfunc main() {\n    panic_assert(2 + 2 == 4)\n    println(true)\n}", 'examples/mikasa/portable-scalar.mika')),
 legacy("mem","mem — Logical memory layouts","mem — Layouts lógicos de memória","numeric",{demo:"import { align_up } from @mem\nfunc main() {\n    match align_up(13,8) {\n        Ok(n) => println(n),\n        Err(e) => println(e),\n    }\n}",example:"examples/mikasa/native-memory.mika",manual:"native-memory.md",manualLinkOnly:true,quickstartFirst:true,conformanceExample:true}),
 legacy("alloc","alloc — Bounded byte allocation","alloc — Alocação limitada de bytes","numeric",{demo:"import { alloc_zeroed_bytes } from @alloc\nfunc main() {\n    match alloc_zeroed_bytes(4) {\n        Ok(bytes) => println(bytes[0]),\n        Err(e) => println(e),\n    }\n}",example:"examples/mikasa/native-memory.mika",manual:"native-memory.md",manualLinkOnly:true,quickstartFirst:true,conformanceExample:true}),
 legacy("ptr","ptr — Checked byte offsets","ptr — Offsets verificados de bytes","numeric",{demo:"import { read_byte } from @ptr\nfunc main() {\n    bytes: Vec<int> = [65,66]\n    match read_byte(&bytes,0) {\n        Ok(value) => println(value),\n        Err(e) => println(e),\n    }\n}",example:"examples/mikasa/native-memory.mika",manual:"native-memory.md",manualLinkOnly:true,quickstartFirst:true,conformanceExample:true}),
 legacy("ascii","ascii — ASCII classification","ascii — Classificação ASCII","data",{demo:"import { is_ascii_digit } from @ascii\nfunc main() {\n    println(is_ascii_digit(53))\n}",example:"examples/mikasa/portable-text.mika",manual:"portable-text.md",manualLinkOnly:true,quickstartFirst:true,conformanceExample:true}),
 legacy("char","char — Unicode scalar helpers","char — Escalares Unicode","data",{demo:"import { is_scalar } from @char\nfunc main() {\n    println(is_scalar(233))\n}",example:"examples/mikasa/portable-text.mika",manual:"portable-text.md",manualLinkOnly:true,quickstartFirst:true,conformanceExample:true}),
 legacy("str","str — UTF-8 text queries (@string alias)","str — Consultas UTF-8 (alias @string)","data",{demo:"import { char_count } from @str\nfunc main() {\n    match char_count(\"café\") {\n        Ok(n) => println(n),\n        Err(e) => println(e),\n    }\n}",example:"examples/mikasa/portable-text.mika",manual:"portable-text.md",manualLinkOnly:true,quickstartFirst:true,conformanceExample:true}),
 legacy("hash","hash — Portable checksums","hash — Somas de verificação portáteis","data",{demo:"import { adler32 } from @hash\nfunc main() {\n    match adler32(\"abc\") {\n        Ok(n) => println(n),\n        Err(e) => println(e),\n    }\n}",example:"examples/mikasa/portable-text.mika",manual:"portable-text.md",manualLinkOnly:true,quickstartFirst:true,conformanceExample:true}),
 legacy('slice','slice — Borrowed comparisons','slice — Comparação por empréstimo','numeric',demo('import { starts_with_ints } from @slice\nfunc main() {\n    values = [1,2,3]\n    prefix = [1,2]\n    println(starts_with_ints(&values,&prefix))\n}',n)),
 legacy('derives','derives — Generated methods','derives — Métodos gerados','language',example('examples/native/derive_records.mika',{manual:'derives.md'})),
 legacy('mika','mika / cstd — Console and processes','mika / cstd — Console e processos','system',{example:'examples/mikasa/cstd.mika',related:['native-io','native-system']}),
 legacy('fs','fs — Files and paths','fs — Arquivos e caminhos','system',{demo:"import { exists } from @fs\nfunc main() {\n    println(exists(\"README.md\"))\n}",example:'examples/mikasa/fs.mika',manual:'portable-files.md',manualLinkOnly:true,quickstartFirst:true,conformanceExample:true,related:['native-fs-classes','native-io']}),
 legacy('time','time — Clocks and durations','time — Relógios e durações','system',example('examples/native/time.mika',{manual:'native-time.md',related:['native-system']})),
 legacy('net','net — Host networking','net — Rede legada','network',example('examples/mikasa/net.mika',{related:['tcp','udp','tls','quic','mqtt','native-net']})),
 legacy('http','http — Legacy HTTP','http — HTTP legado','network',example('examples/mikasa/http.mika',{related:['native-http']})),
 legacy('url','url — URL utilities','url — Utilitários de URL','network',example('examples/mikasa/url.mika')),
 legacy('ws','ws — Legacy WebSocket','ws — WebSocket legado','network',example('examples/mikasa/ws.mika',{related:['ws']})),
 legacy('json','json — Legacy typed JSON','json — JSON tipado legado','data',example('examples/mikasa/stdlib-typed-json.mika',{related:['native-json-documents','native-formats']})),
 legacy('csv_text','csv_text — Text CSV','csv_text — CSV textual','data',example('examples/mikasa/csv_normalize.mika')),
 legacy('kv','kv — Local key/value store','kv — Armazenamento chave/valor','data',{manual:'mikasa-kv.md'}),
 legacy('db','db — SQLite and Postgres','db — SQLite e Postgres','data',{manual:'mikasa-db.md'}),
 legacy('text_data','text_data — UTF-8 and bytes','text_data — UTF-8 e bytes','data',{manual:'text-data.md',example:'examples/mikasa/text_data.mika',related:['native-buffer','native-data']}),
 legacy('crypto','crypto — Hashes and cryptography','crypto — Hashes e criptografia','security',example('examples/mikasa/crypto.mika',{related:['native-data']})),
 legacy('pqc','pqc — Post-quantum keys','pqc — Chaves pós-quânticas','security',{manual:'pqc-quickstart.md'}),
 legacy('reflect','reflect — Dynamic reflection','reflect — Reflexão dinâmica','language',{related:['native-reflect'],demo:'import { of } from @reflect\nstruct Point { x: int, y: int }\nfunc main() {\n    p = Point { x: 1, y: 2 }\n    r = of(p)\n    println(r.get("x").unwrap())\n}'}),
 legacy('zlib_bytes','zlib_bytes — Portable zlib','zlib_bytes — Zlib portátil','data',{manual:'astra-portable-zlib.md',related:['native-data']}),
 legacy('portable_data','portable_data — Checked data','portable_data — Dados verificados','data',{demo:'import { portable_scalar_count } from @portable_data\nfunc main() {\n    match portable_scalar_count("café") {\n        Ok(count) => { println(count) },\n        Err(code) => { println(code) },\n    }\n}'}),
 legacy('grep','grep — Search lines','grep — Busca de linhas','utilities',example('examples/native/grep.mika',{manual:'astra-utilities.md'})),
 legacy('awk','awk — Field processing','awk — Processamento de campos','utilities',example('examples/mikasa/astra-utilities.mika',{manual:'astra-utilities.md'})),
 legacy('fd','fd — Find files','fd — Busca de arquivos','utilities',example('examples/mikasa/astra-utilities.mika',{manual:'astra-utilities.md'})),
 legacy('du','du — Directory size','du — Tamanho de diretórios','utilities',example('examples/mikasa/astra-utilities.mika',{manual:'astra-utilities.md'})),
 legacy('jq','jq — JSON query','jq — Consulta JSON','utilities',example('examples/mikasa/astra-utilities.mika',{manual:'astra-jq.md'})),
 legacy('csv','csv — Native CSV stream','csv — Fluxo CSV nativo','utilities',example('examples/native/csv_filter.mika',{manual:'astra-csv.md'})),
 legacy('native_base64','native_base64 — Streaming Base64','native_base64 — Base64 em fluxo','utilities',example('examples/native/base64.mika',{manual:'mikasa-native-base64.md',related:['native-data']})),
 legacy('zlib','zlib — Native compression','zlib — Compressão nativa','data',example('examples/native/zlib_filter.mika',{manual:'astra-native-zlib.md',related:['native-data']})),
 legacy('std/utf8.mika','utf8.mika — UTF-8 boundaries','utf8.mika — Limites UTF-8','utilities',example('examples/mikasa/utf8-map.mika',{manual:'portable-utf8-map.md'})),
 legacy('std/bounded_map.mika','bounded_map.mika — Bounded map','bounded_map.mika — Mapa limitado','utilities',example('examples/mikasa/utf8-map.mika',{manual:'portable-utf8-map.md'})),
 legacy('std/portable_csv_table.mika','portable_csv_table.mika — CSV tables','portable_csv_table.mika — Tabelas CSV','utilities',example('examples/mikasa/stdlib-csv.mika')),
 legacy('std/portable_json.mika','portable_json.mika — JSON atoms','portable_json.mika — Átomos JSON','utilities',example('examples/mikasa/stdlib-typed-json.mika')),
 legacy('std/portable_json_document.mika','portable_json_document.mika — JSON Pointer','portable_json_document.mika — JSON Pointer','utilities',example('examples/mikasa/stdlib-typed-json.mika')),
];
// Only the canonical shared-service pages own raw gateway signatures.
// Aliases (TCP/UDP, document format guides) link to the shared API instead.
// New ergonomic adapters/classes are documented independently from the raw
// wrapper file; private functions in that file are not public signatures.
export function rawServiceGuides(){
 return nativeLibraryGuides.filter(g=>g.module.startsWith('native_')&&g.gateway!==false&&!g.sharedApi);
}
export function rawServiceSymbols(guide,loader,source){
 const block=new RegExp('name:\\s*"'+guide.module+'"\\s*,[\\s\\S]*?exports:\\s*&\\[([^\\]]*)\\]').exec(loader);
 if(!block)throw Error('Missing native service export list: '+guide.module);
 const allowed=new Set([...block[1].matchAll(/"(\w+)"/g)].map(m=>m[1]));
 const names=[...source.matchAll(/^\s*(?:pub\s+)?func\s+[^\r\n(]+?\b(\w+)\s*\(/gm)].map(m=>m[1]);
 const exported=[...new Set(names.filter(name=>allowed.has(name)))];
 if(!exported.length)throw Error('Missing public raw wrappers: '+guide.module);
 return exported;
}
export function documentsSymbol(guide,markdown,name){
 const exact=new RegExp('\\b'+name+'\\b');
 if(!guide.groupedSignatures)return new RegExp('\\b'+name+'\\s*\\(').test(markdown);
 if(exact.test(markdown))return true;
 // Math groups binary64/binary32 counterparts using a documented suffix.
 return name.endsWith('_f32')&&markdown.includes('_f32')&&new RegExp('\\b'+name.slice(0,-4)+'\\b').test(markdown);
}
export const allLibraries=[...nativeLibraryGuides,...legacyLibraryGuides];
export const catalogGuide={key:'library-index',file:'library-index.md',en:'Library catalogue',pt:'Catálogo de bibliotecas',after:'stdlib-reference',catalog:true};
export function catalogMarkdown(locale){
 const pt=locale==='pt-br';
 const lines=['# '+(pt?'Catálogo de bibliotecas':'Library catalogue'),'',
   pt?'Cada módulo tem sua própria página. Escolha pela função ou protocolo; confira as assinaturas, o backend aceito, o exemplo e os limites.':'Each module has its own page. Choose by operation or protocol, then check signatures, backend support, examples and limits.','',
   pt?'[Referência das bibliotecas padrão](stdlib-reference.md) · [Serviços nativos compartilhados](native-services.md)':'[Standard library reference](stdlib-reference.md) · [Shared native services](native-services.md)',''];
 lines.push(pt?'Use imports reservados como `import { quic_client } from @quic` e `import { read_file } from @std`. WebSocket antigo permanece em @ws_legacy; as funções JSON tipadas legadas continuam disponíveis em @json.':'Use reserved imports such as `import { quic_client } from @quic` and `import { read_file } from @std`. The old WebSocket library remains at @ws_legacy; the legacy typed JSON functions are still available from @json.','');
 for(const group of groups){
  lines.push('## '+group[pt?'pt':'en'],'');
  for(const lib of allLibraries.filter(l=>l.group===group.id)) lines.push('- ['+lib[pt?'pt':'en']+']('+lib.file+')');
  lines.push('');
 }
 return lines.join('\n');
}
// Split only real level-two headings, never a heading inside a code fence.
export function moduleSections(source){
 const result=new Map(); let name=null, buffer=[], fence=false;
 const save=()=>{if(name!==null)result.set(name,buffer.join('\n').trim())};
 for(const line of source.replaceAll('\r','').split('\n')){
   if(/^\x60\x60\x60/.test(line))fence=!fence;
   if(!fence&&/^## /.test(line)){save();name=line.slice(3).trim();buffer=[]}
   else if(name!==null)buffer.push(line);
 }
 save(); return result;
}
function repositoryLink(path){return 'https://github.com/liy77/mikasa/blob/main/'+path}
export function legacyMarkdown(guide,locale,sections,manualText='',exampleText=''){
 const pt=locale==='pt-br'; const section=sections.get(guide.section);
 if(!section)throw Error('Missing library API section: '+guide.section);
 const lines=['# '+guide[pt?'pt':'en'],'',
  pt?'[Todas as bibliotecas](library-index.md) · [Referência geral](stdlib-reference.md)':'[All libraries](library-index.md) · [General reference](stdlib-reference.md)',''];
 const addDemo=()=>lines.push('## '+(pt?'Exemplo':'Example'),'',pt?'Salve como main.mika. Para Native, use `mikasa run main.mika`. Para a VM, use `astra run main.mika`.':'Save as main.mika. For Native, use `mikasa run main.mika`. For the VM, use `astra run main.mika`.','','```mika',guide.demo,'```','');
 if(guide.demo&&guide.quickstartFirst)addDemo();
 lines.push('## '+(pt?'API e compatibilidade':'API and compatibility'),'',section,'');
 if(guide.demo&&!guide.quickstartFirst)addDemo();
 if(exampleText&&!guide.demo){lines.push('## '+(pt?'Exemplo completo':'Complete example'),'',
   pt?'O código abaixo vem diretamente do exemplo versionado no repositório. Confira os backends e requisitos acima.':'The code below comes directly from the versioned repository example. Check the supported backends and requirements above.','','```mika',exampleText.replaceAll('\r','').trimEnd(),'```','')}
 if(guide.example){lines.push('## '+(pt?'Exemplo no repositório':'Repository example'),'',
  '['+(guide.conformanceExample?(pt?'Abrir testes completos':'Open full conformance example'):(pt?'Abrir código-fonte completo':'Open full example source'))+']('+repositoryLink(guide.example)+'). '+(pt?'Use a rota de execução indicada no guia ou no código; exemplos de rede podem exigir um serviço de teste local.':'Use the execution route indicated in the guide or source; network examples may require a local test service.'),'')}
 if(manualText){
   // Related manuals contain the tested examples and precise backend boundaries.
   // Preserve their headings below the API overview and never invent signatures.
   const body=manualText.replaceAll('\r','').replace(/^# [^\n]+\n/,'').replace(/^\s*\[(?:English|Português \(Brasil\))\]\(\.\.\/(?:en|pt-br)\/[^)]+\)\s*/,'').trim();
   lines.push('## '+(pt?'Guia detalhado':'Detailed guide'),'','['+(pt?'Abrir guia original':'Open original guide')+']('+guide.manual+')','');
   if(!guide.manualLinkOnly)lines.push(body,'');
 }
 if(guide.related?.length){
  lines.push('## '+(pt?'Bibliotecas relacionadas':'Related libraries'),'');
  for(const key of guide.related){const rel=allLibraries.find(l=>l.key===key);if(!rel)throw Error('Unknown related library '+key);lines.push('- ['+rel[pt?'pt':'en']+']('+rel.file+')')}
  lines.push('');
 }
 lines.push(pt?'Veja [como executar com o Mikasa Native, a Astra VM, o JIT e o Rust gerado](stdlib-data-io.md).':'See [running with Mikasa Native, Astra VM, JIT and generated Rust](stdlib-data-io.md).','');
 return lines.join('\n');
}
