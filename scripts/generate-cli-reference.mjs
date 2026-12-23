// Build both workspace binaries first; then run:
// node scripts/generate-cli-reference.mjs [--check] path/to/mikasa path/to/astra
import {execFileSync} from 'node:child_process';
import {mkdirSync, readFileSync, writeFileSync} from 'node:fs';
import {dirname, resolve, join} from 'node:path';
import {fileURLToPath} from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const escape = s => s.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;');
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
    const help = read(path).replaceAll('\r\n','\n').trimEnd();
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
'c-lib':'Gera biblioteca estática e cabeçalho para uso por C no sistema anfitrião.',
'init':'Cria um projeto Mikasa sem depender de Cargo.',
'install':'Instala dependências e registra suas versões no projeto.',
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
'check':'Verifica sintaxe, imports e avisos sem compilar.',
'astra':'Interface dos backends: VM, artefatos portáteis, AOT e JIT.',
'astra property':'Testa uma propriedade inteira pura de forma exaustiva no domínio indicado usando um executável nativo.',
'astra run':'Executa código-fonte ou um artefato Astra portátil.',
'astra build':'Gera pacote portátil .ast ou executável nativo.',
'astra check':'Verifica código Mikasa ou, por opção, um subconjunto do Astra.',
'astra native':'Gera um executável independente; atalho para astra build --native.',
'astra jit':'Compila e executa o subconjunto aceito no processo atual usando Cranelift.',
'astra native-hosted-json':'Executa JSON no perfil nativo hospedado de Windows ou Linux.',
'astra watch':'Refaz a verificação do código nativo quando os arquivos mudam.',
'astra test':'Roda o programa de teste na VM com arquivos em memória e relógio determinístico.',
'astra lock':'Registra as entradas locais de uma compilação nativa direta.',
'astra native-hosted-pqc':'Executa o perfil fechado ML-KEM-768 pelo hospedeiro no Windows ou Linux.',
'astra targets':'Lista os alvos nativos e o padrão da máquina atual.',
'astra fd':'Busca arquivos regulares por nome literal em uma árvore de diretórios.',
'astra jit-pqc':'Compila o perfil fechado ML-KEM-768 no JIT Cranelift.',
'astra du':'Mede o tamanho dos arquivos regulares de uma árvore de diretórios.',
'astra jq':'Seleciona valores de JSON em arquivos ou na entrada padrão sem jq externo.',
'astra native-hosted-file':'Executa o perfil nativo com acesso de leitura a um arquivo concedido.',
'astra native-hosted-list':'Lista um diretório explicitamente autorizado no perfil nativo.',
'astra run-guarded':'Executa fonte explícito sem as chamadas legadas de rede e processos.',
'astra native-hosted-write':'Substitui um único arquivo autorizado no perfil nativo.',
'astra jit-hosted-file':'Executa no JIT opcional o perfil fechado de acesso a arquivos.',
'astra native-hosted-csv':'Lê, edita e serializa uma tabela CSV limitada no backend nativo.',
};
function render(entries, pt) {
  const title = pt ? 'Referência da linha de comando' : 'Command-line reference';
  const intro = pt ? 'Comece com mikasa init, confira o projeto com mikasa check e use mikasa run para executá-lo. Para produzir um executável independente do subconjunto nativo, use astra native. Um teste que passa na VM não garante compatibilidade com AOT ou JIT.' : 'Start with mikasa init, check the project with mikasa check, and run it with mikasa run. Use astra native to produce a standalone executable of the native subset. A passing VM test does not guarantee AOT or JIT compatibility.';
  const guide = pt ? 'Cada entrada inclui a ajuda literal do binário: <VALOR> é obrigatório, [VALOR] é opcional. Defaults, aliases públicos e valores aceitos aparecem junto da opção. Use --help depois de qualquer comando. O subcomando help também navega pela ajuda; não executa seu programa.' : 'Each entry includes the binary’s literal help: <VALUE> is required, [VALUE] is optional. Defaults, public aliases and allowed values appear beside each option. Append --help to any command. The help subcommand also navigates the tree; it does not run your program.';
  const other = pt ? 'English' : 'Português', lang = pt ? 'pt-BR':'en', alt = pt ? 'en':'pt-BR', prefix = pt ? '../../../':'../../', docsHome = pt ? 'docs/pt-br/':'docs/', otherSite = pt ? 'docs/cli-reference/':'docs/pt-br/cli-reference/';
  const items = entries.map(({cmd,help}) => {
    const desc = pt ? ptDescriptions[cmd.replace(/^mikasa /,'')] : help.split('\n\n')[0];
    if (!desc) throw Error('Missing Portuguese description for '+cmd);
    return {cmd,help,desc,id:cmd.replaceAll(' ','-')};
  });
  const toc = pt ? 'Índice' : 'Command index';
  const md = '# '+title+'\n\n['+other+'](../'+(pt?'en':'pt-br')+'/cli-reference.md)\n\n'+intro+'\n\n'+guide.replace(/(<[A-Z]+>|\[[A-Z]+\])/g,'`$1`')+'\n\n## '+toc+'\n\n'+items.map(x=>'- [`'+x.cmd+'`](#'+x.id+')').join('\n')+'\n\n'+items.map(x=>'## '+x.cmd+'\n\n'+x.desc+'\n\n```text\n'+x.help+'\n```').join('\n\n')+'\n';
  const h = '<!doctype html>\n<html lang="'+lang+'"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="color-scheme" content="light dark"><title>'+title+' | Mikasa</title><script src="'+prefix+'assets/theme.js"></script><link rel="stylesheet" href="'+prefix+'assets/mikasa.css"><link rel="stylesheet" href="'+prefix+'docs/docs.css"></head><body><header class="site-header"><div class="shell header-inner"><a class="brand" href="'+prefix+'"><img src="'+prefix+'assets/mikasa-bird.png" width="38" height="38" alt="">Mikasa</a><nav><a href="'+prefix+docsHome+'">Docs</a> · <a lang="'+alt+'" hreflang="'+alt+'" href="'+prefix+otherSite+'">'+other+'</a></nav></div></header><main class="shell"><h1>'+title+'</h1><p>'+escape(intro)+'</p><p>'+escape(guide)+'</p><nav aria-label="'+toc+'" id="index"><h2>'+toc+'</h2><ul>'+items.map(x=>'<li><a href="#'+x.id+'"><code>'+x.cmd+'</code></a></li>').join('\n')+'</ul></nav>'+items.map(x=>'<section id="'+x.id+'"><h2><code>'+x.cmd+'</code></h2><p>'+escape(x.desc)+'</p><pre style="overflow:auto"><code data-lang="text">'+escape(x.help)+'</code></pre><a href="#index">↑ '+toc+'</a></section>').join('\n')+'</main></body></html>\n';
  return {md,h};
}
function main(args) {
  const check = args[0] === '--check'; if(check) args.shift();
  if (args.length !== 2) throw Error('Usage: node scripts/generate-cli-reference.mjs [--check] PATH_TO_MIKASA PATH_TO_ASTRA');
  const entries = args.flatMap((p,i) => collect(i?'astra':'mikasa', path=>execFileSync(resolve(p), [...path,'--help'], {encoding:'utf8',env:{...process.env,LANG:'C',LC_ALL:'C',COLUMNS:'100',NO_COLOR:'1',CLICOLOR_FORCE:'0'}})));
  for (const pt of [false,true]) {
    const {md,h} = render(entries,pt);
    for (const [path,data] of [[join(root,'docs',pt?'pt-br':'en','cli-reference.md'),md],[join(root,'site/docs',pt?'pt-br':'','cli-reference/index.html'),h]]) {
      if(check) { if(readFileSync(path,'utf8')!==data) throw Error('Outdated CLI documentation: '+path); }
      else { mkdirSync(dirname(path),{recursive:true}); writeFileSync(path,data); }
    }
  }
  console.log(entries.length+' CLI help entries × 2 languages ('+(check?'verified':'generated')+')');
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main(process.argv.slice(2));
