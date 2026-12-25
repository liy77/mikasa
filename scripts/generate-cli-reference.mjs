// Build both workspace binaries first; then run:
// node scripts/generate-cli-reference.mjs [--check] path/to/mikasa path/to/astra
import {execFileSync} from 'node:child_process';
import {mkdirSync, readFileSync, writeFileSync} from 'node:fs';
import {dirname, resolve, join} from 'node:path';
import {fileURLToPath} from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const examples = JSON.parse(readFileSync(join(root,'scripts','cli-examples.json'),'utf8'));
const receipt = JSON.parse(readFileSync(join(root,'docs','cli-example-results.json'),'utf8'));
const imageExamples = new Set(['mikasa init','mikasa install','mikasa build','mikasa test','mikasa rust bind','mikasa prepare','astra native-hosted-json']);
const notices = {
  'jit': ['Requer o SDK compilado com JIT; este comando não foi executado nesta coleta.','Requires a JIT-enabled SDK; this command was not executed in this capture.'],
  'rust-backend': ['Requer o backend Rust e suas dependências; não executado nesta coleta.','Requires the Rust backend and its dependencies; not executed in this capture.'],
  'updates-installation': ['Não executado automaticamente: substitui a instalação ativa.','Not executed automatically: replaces the active installation.'],
};
function sizeLabel(bytes,pt) {
  const unit = bytes >= 1024**2 ? 'MiB' : bytes >= 1024 ? 'KiB' : 'B';
  const number = unit==='MiB' ? bytes/1024**2 : unit==='KiB' ? bytes/1024 : bytes;
  return new Intl.NumberFormat(pt?'pt-BR':'en-US',{maximumFractionDigits:2}).format(number)+' '+unit;
}
export function renderExample(cmd,pt) {
  const e=examples[cmd], r=receipt.results[cmd];
  if(!e || !r)throw Error('Missing CLI example or receipt for '+cmd);
  if(r.state==='failed')throw Error('Unresolved CLI example failure: '+cmd);
  if(r.steps && JSON.stringify(r.steps.map(s=>s.command))!==JSON.stringify(e.commands))throw Error('Stale CLI capture: '+cmd);
  let result='';
  if(r.state==='not-run'){
    const note=notices[r.reason];if(!note)throw Error('Unknown untested reason: '+r.reason);
    result='**'+(pt?'Não executado':'Not executed')+'** · '+note[pt?0:1];
  }else{
    const parts=r.steps.map(s=>{
      const lines=[];
      if(r.steps.length>1)lines.push('$ '+s.command);
      if(s.stdout)lines.push(s.stdout);
      if(s.stderr)lines.push((pt?'[diagnóstico]':'[diagnostic]')+'\n'+s.stderr);
      if(!s.stdout&&!s.stderr)lines.push(pt?'(sem saída)':'(no output)');
      return lines.join('\n');
    });
    const label=r.state==='expected-diagnostic'?(pt?'Diagnóstico esperado, verificado':'Expected diagnostic, verified'):(pt?'Saída real verificada':'Verified actual output');
    result='**'+label+'** · Linux x86-64 · '+(pt?'código(s) de saída':'exit code(s)')+' '+r.steps.map(s=>s.exit).join(', ')+'\n\n```text\n'+parts.join('\n\n')+'\n```';
    if(r.artifacts?.length)result+='\n\n'+(pt?'**Artefatos gerados:**':'**Generated artifacts:**')+' '+r.artifacts.map(a=>'`'+a.path+'` ('+sizeLabel(a.bytes,pt)+')').join(' · ')+'.';
    if(imageExamples.has(cmd)){
      const asset='cli-'+cmd.replaceAll(' ','-')+'.png';
      result+='\n\n!['+(pt?'Saída real de ':'Real output of ')+cmd+'](https://liy77.github.io/mikasa/assets/'+asset+')';
    }
  }
  const config=cmd==='mikasa prepare' ? '\n\n```text\n'+readFileSync(join(root,'examples','native','rust-imports','properties.kson'),'utf8').trim()+'\n```' : '';
  return '**'+(pt?'Exemplo prático':'Practical example')+'**\n\n'+e[pt?'pt':'en']+config+'\n\n```sh\n'+e.commands.join('\n')+'\n```\n\n'+result;
}
export function children(help) {
  const lines = help.split('\n'), start = lines.indexOf('Commands:');
  if (start < 0) return [];
  const names = [];
  for (const line of lines.slice(start + 1)) {
    if (!/^\s/.test(line)) break;
    const match = /^  ([a-z0-9][a-z0-9-]*)(?:  +|$)/.exec(line);
    if (match && match[1] !== 'help') names.push(match[1]);
  }
  return names;
}
export function collect(name, read) {
  const entries = [];
  function visit(path) {
    const help = read(path).replaceAll('\r\n','\n').replace(/(Usage: (?:mikasa|astra))\.exe\b/g,'$1').replace(/[ \t]+$/gm, '').trimEnd();
    if (!help.includes('Usage: ' + [name,...path].join(' '))) throw Error('Unexpected help for ' + [name,...path].join(' '));
    entries.push({cmd:[name,...path].join(' '), help});
    for (const child of children(help)) visit([...path,child]);
  }
  visit([]); return entries;
}
const ptDescriptions = {
'mikasa':'Interface de projetos: configuração, dependências, compilação e execução.',
'run':'Executa o programa de entrada do projeto ou um arquivo indicado.',
'run-guarded-rust':'Compila e executa o subconjunto HTTP restrito com Rust nativo.',
'jit-guarded':'Executa o subconjunto HTTP restrito no JIT Cranelift opcional.',
'aot-guarded':'Executa o subconjunto HTTP restrito como código nativo hospedado em Windows ou Linux x86-64.',
'config':'Exibe as configurações atuais do projeto.',
'config init':'Cria um mikasa.toml de exemplo sem sobrescrever um arquivo existente.',
'jit':'Executa pelo JIT opcional do Astra.',
'verify':'Verifica condições inteiras selecionadas sem executar o programa.',
'proof':'Verifica os tipos de um arquivo de prova limitado; não executa o programa Mikasa.',
'fix':'Explica um conflito de empréstimo sem editar o arquivo.',
'inspect':'Resume um arquivo local sem executá-lo nem resolver imports.',
'doctor':'Verifica o projeto, Cargo e rustc sem alterar arquivos.',
'js-lib':'Gera addon nativo Node-API (.node), módulo ES e declarações TypeScript a partir de funções Mikasa.',
'c-lib':'Gera biblioteca estática e cabeçalho para uso por C no sistema anfitrião.',
'init':'Cria um projeto Mikasa sem depender de Cargo.',
'prepare':'Restaura explicitamente dependências Cargo e adaptadores Rust confiáveis declarados em properties.kson.',
'port-rust':'Converte fontes Rust para Mikasa Precise com verificação de ida e volta.',
'package':'Gerencia fontes Mikasa com revisão fixa e cache compartilhado.',
'package add':'Registra um pacote-fonte GitHub com commit imutável.',
'package install':'Restaura as revisões registradas em mikasa-packages.lock.',
'package list':'Lista os pacotes-fonte e suas revisões travadas.',
'package remove':'Remove um pacote do projeto sem apagar o cache compartilhado.',
'rust':'Prepara fontes Rust locais para imports naturais no Native AOT.',
'rust bind':'Compila um arquivo Rust ou crate local confiável em um adaptador nativo com cache.',
'cargo':'Baixa crates Cargo e prepara adaptadores nativos explícitos.',
'cargo fetch':'Baixa ou restaura crates travadas sem compilar nem executar scripts de build.',
'cargo bind':'Compila um adaptador Rust confiável e travado para ABI C, sem transpilação do aplicativo.',
'cargo remove':'Remove uma crate do grafo gerenciado sem apagar o cache global.',
'cargo unbind':'Remove apenas o módulo gerado do adaptador para o alvo atual, preservando o cache.',
'install':'Instala dependências e registra suas versões; @cargo/NAME baixa para o cache compartilhado.',
'remove':'Remove uma dependência do manifesto e do arquivo de versões.',
'list':'Lista as dependências declaradas.',
'cache':'Mostra ou limpa os caches de transpilação e registro.',
'build':'Compila um arquivo, diretório ou entrada configurada.',
'format':'Formata código Mikasa e MocidaUI preservando comentários.',
'vm':'Acessa o interpretador, verificador e empacotador do Astra.',
'vm run':'Interpreta um arquivo Mikasa no Astra.',
'vm check':'Verifica ownership sem executar o programa.',
'vm build':'Gera um pacote Astra ou executável nativo.',
'vm lock':'Registra as entradas locais exatas da compilação nativa.',
'update':'Baixa a nightly mais recente e substitui a instalação atual.',
'check':'Verifica sintaxe, imports e avisos; selecione um backend para validação específica.',
'lock':'Registra as fontes exatas da compilação nativa.',
'jq':'Seleciona e filtra JSON em fluxo, sem jq externo.',
'grep':'Busca texto literal ou expressão regular em arquivos e stdin.',
'awk':'Projeta campos de registros de texto.',
'fd':'Busca arquivos por nome literal.',
'du':'Mede bytes de arquivos regulares.',
'astra native-services':'Compila PE/ELF real e executa com host de serviços explícito.',
'astra':'Interface dos backends: VM, artefatos portáteis, AOT e JIT.',
'astra property':'Testa uma propriedade inteira pura de forma exaustiva no domínio indicado usando um executável nativo.',
'astra run':'Executa código-fonte ou um artefato Astra portátil.',
'astra build':'Gera pacote portátil .ast ou executável nativo.',
'astra check':'Verifica código Mikasa ou, por opção, um subconjunto do Astra.',
'astra native':'Gera um executável independente; atalho para astra build --native.',
'astra jit':'Compila e executa o subconjunto aceito no processo atual usando Cranelift.',
'astra native-hosted-json':'Executa JSON no perfil nativo hospedado de Windows ou Linux.',
'astra watch':'Refaz a verificação do código nativo quando os arquivos mudam.',
'astra test':'Roda testes nomeados, ou o programa na VM com arquivos em memória e relógio determinístico.',
'test':'Roda os blocos de teste nomeados de um arquivo Mikasa.',
'astra lock':'Registra as entradas locais de uma compilação nativa direta.',
'astra native-hosted-pqc':'Executa o perfil fechado ML-KEM-768 pelo hospedeiro no Windows ou Linux.',
'astra targets':'Lista os alvos nativos e o padrão da máquina atual.',
'astra fd':'Busca arquivos regulares por nome literal em uma árvore de diretórios.',
'astra jit-pqc':'Compila o perfil fechado ML-KEM-768 no JIT Cranelift.',
'astra du':'Mede o tamanho dos arquivos regulares de uma árvore de diretórios.',
'astra grep':'Busca texto em arquivos e stdin.',
'astra awk':'Projeta campos de registros textuais.',
'astra jq':'Seleciona valores de JSON em arquivos ou na entrada padrão sem jq externo.',
'astra native-hosted-file':'Executa o perfil nativo com acesso de leitura a um arquivo concedido.',
'astra native-hosted-list':'Lista um diretório explicitamente autorizado no perfil nativo.',
'astra run-guarded':'Executa fonte explícito sem as chamadas legadas de rede e processos.',
'astra native-hosted-write':'Substitui um único arquivo autorizado no perfil nativo.',
'astra jit-hosted-file':'Executa no JIT opcional o perfil fechado de acesso a arquivos.',
'astra native-hosted-csv':'Lê, edita e serializa uma tabela CSV limitada no backend nativo.',
};
export function render(entries, pt) {
  const title = pt ? 'Referência da linha de comando' : 'Command-line reference';
  const intro = pt ? 'Comece com mikasa init, confira o projeto com mikasa check e use mikasa run para executá-lo. O padrão de run/build é AOT nativo; use --backend vm/rust explicitamente. Para gerar executável independente, use mikasa build; fontes com #[js.export] e sem main geram addon Node-API, ou selecione --target napi. Um teste que passa na VM não garante compatibilidade com AOT ou JIT.' : 'Start with mikasa init, check the project with mikasa check, and run it with mikasa run. Run/build default to native AOT; select --backend vm or rust explicitly. Use mikasa build for standalone executables; sources with #[js.export] and no main build Node-API addons, or select --target napi. A passing VM test does not guarantee AOT or JIT compatibility.';
  const guide = pt ? 'Cada entrada inclui a ajuda literal do binário: <VALOR> é obrigatório, [VALOR] é opcional. Defaults, aliases públicos e valores aceitos aparecem junto da opção. Use --help depois de qualquer comando. O subcomando help também navega pela ajuda; não executa seu programa.' : 'Each entry includes the binary’s literal help: <VALUE> is required, [VALUE] is optional. Defaults, public aliases and allowed values appear beside each option. Append --help to any command. The help subcommand also navigates the tree; it does not run your program.';
  const other = pt ? 'English' : 'Português';
  const items = entries.map(({cmd,help}) => {
    const desc = pt ? ptDescriptions[cmd.replace(/^mikasa /,'')] : help.split('\n\n')[0];
    if (!desc) throw Error('Missing Portuguese description for '+cmd);
    return {cmd,help,desc,id:cmd.replaceAll(' ','-')};
  });
  const toc = pt ? 'Índice' : 'Command index';
  const counts=entries.reduce((a,x)=>{const state=receipt.results[x.cmd]?.state;a[state]=(a[state]||0)+1;return a;},{});
  const measured=(counts.passed||0)+(counts['expected-diagnostic']||0);
  const status=pt?('**'+measured+'/'+entries.length+' comandos com execução registrada** · '+(counts['not-run']||0)+' não executado(s) · '+(counts['expected-diagnostic']||0)+' diagnóstico(s) esperado(s).'):('**'+measured+'/'+entries.length+' commands with recorded execution** · '+(counts['not-run']||0)+' not executed · '+(counts['expected-diagnostic']||0)+' expected diagnostic(s).');
  const summary = pt ? 'Os exemplos usam arquivos de teste públicos e resultados registrados de uma execução Linux x86-64. Imagens mostram os dados reais renderizados; caminhos e saídas longas foram normalizados ou recortados. Comandos opcionais não executados são identificados. [Reproduza os exemplos](../../examples/cli-reference/) · [Resultados, códigos de saída e tamanhos brutos](https://github.com/liy77/mikasa/blob/main/docs/cli-example-results.json). Execute os comandos em uma cópia de teste preparada conforme o guia; use PE/.exe no Windows em vez de ELF.' : 'Examples use public fixtures and recorded Linux x86-64 output. Images render actual recorded results; paths and long output are normalized or excerpted. Optional commands not executed are labeled. [Reproduce the examples](../../examples/cli-reference/) · [Raw results, exit codes and sizes](https://github.com/liy77/mikasa/blob/main/docs/cli-example-results.json). Run the commands in a prepared disposable directory as shown in the guide; use PE/.exe on Windows instead of ELF.';
  const md = '# '+title+'\n\n['+other+'](../'+(pt?'en':'pt-br')+'/cli-reference.md)\n\n'+intro+'\n\n'+guide.replace(/(<[A-Z]+>|\[[A-Z]+\])/g,'`$1`')+'\n\n'+status+'\n\n'+summary+'\n\n## '+toc+'\n\n'+items.map(x=>'- [`'+x.cmd+'`](#'+x.id+')').join('\n')+'\n\n'+items.map(x=>'## '+x.cmd+'\n\n'+x.desc+'\n\n'+renderExample(x.cmd,pt)+'\n\n<!-- cli-help:start -->\n```text\n'+x.help+'\n```\n<!-- cli-help:end -->').join('\n\n')+'\n';
  return md;
}
function main(args) {
  const check = args[0] === '--check'; if(check) args.shift();
  if (args.length !== 2) throw Error('Usage: node scripts/generate-cli-reference.mjs [--check] PATH_TO_MIKASA PATH_TO_ASTRA');
  const entries = args.flatMap((p,i) => collect(i?'astra':'mikasa', path=>execFileSync(resolve(p), [...path,'--help'], {encoding:'utf8',env:{...process.env,LANG:'C',LC_ALL:'C',COLUMNS:'100',NO_COLOR:'1',CLICOLOR_FORCE:'0'}})));
  const actual = new Set(entries.map(e=>e.cmd));
  for(const key of Object.keys(examples))if(!actual.has(key))throw Error('Stale CLI example: '+key);
  for(const key of Object.keys(receipt.results))if(!actual.has(key))throw Error('Stale CLI receipt: '+key);
  for (const pt of [false,true]) {
    const data = render(entries,pt);
    const path = join(root,'docs',pt?'pt-br':'en','cli-reference.md');
    if(check) { if(readFileSync(path,'utf8')!==data) throw Error('Outdated CLI documentation: '+path); }
    else { mkdirSync(dirname(path),{recursive:true}); writeFileSync(path,data); }
  }
  console.log(entries.length+' CLI help entries × 2 languages ('+(check?'verified':'generated')+')');
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main(process.argv.slice(2));
