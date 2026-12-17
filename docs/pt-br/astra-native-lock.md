# Builds nativos com fontes travadas

[English](../en/astra-native-lock.md)

Use `astra lock` para registrar o fonte de entrada e todos os arquivos
locais que o Astra realmente abre para um alvo. Versione o lock no Git.
Em CI, use `--locked`: se um arquivo mudou, sumiu ou a resolução passou
a escolher outro arquivo, a compilação para antes de criar o executável.

```sh
# Gera astra.linux-x86_64.lock no projeto. Não cria um executável.
astra lock --target linux-x86_64

# Confere o lock e faz a checagem nativa, sem gravar nada.
astra check --native --locked --target linux-x86_64

# Emite o executável após a conferência.
astra native --locked --target linux-x86_64
# Equivalente: astra build --native --locked --target linux-x86_64

# Após uma alteração intencional no fonte, atualize e revise o diff no Git.
astra lock --update --target linux-x86_64
```

Se você usa o binário `mikasa`, os mesmos arquivos são compatíveis com
`mikasa vm lock` e `mikasa vm build --native --locked`. Ambos aceitam os
mesmos alvos e usam o padrão de `mikasa.toml` quando configurado. O nome
inclui o alvo; você pode manter lado a lado `astra.linux-x86_64.lock` e
`astra.windows-x86_64.lock`.

## Caminhos e escopo

- Sem `mikasa.toml`, a raiz do lock é a pasta do fonte de entrada. Se os
  imports saem dessa pasta para outra parte do projeto, coloque um
  `mikasa.toml` na raiz comum. Imports absolutos e arquivos que resolvem
  para fora do projeto, inclusive por link simbólico, são recusados no
  modo travado.
- O nome padrão do lock fica na raiz, mesmo se você executar o comando
  de uma subpasta. Para outro nome ou caminho, use `astra lock -o PATH`
  e depois `astra native --locked --lockfile PATH`. Esses caminhos explícitos
  são relativos ao terminal, não ao TOML.
- O lock é JSON versionado. Ele guarda o alvo, caminhos relativos à raiz
  e SHA-256 dos **bytes** de cada arquivo, na ordem em que são lidos. A
  checagem mede os mesmos bytes que passam ao parser; não relê os fontes
  depois de verificá-los. Não depende do nome da máquina, da data nem do
  caminho absoluto do checkout.
- Um import excluído por `#[config]` não é lido. Alterar esse arquivo
  inativo não invalida o lock. Alterar os bytes de um arquivo já incluído,
  mesmo que só num comentário ou trecho inativo, invalida.
- O lock não instala dependências, não usa Cargo ou rede e não muda a
  compilação comum sem `--locked`. Ele cobre o AOT direto, não o
  transpiler Rust, o JIT, a VM ou o ambiente de execução. Não é assinatura
  digital nem prova de procedência: revise e guarde o lock em uma fonte confiável.

Para reproduzir o mesmo binário, fixe também a versão/build do Astra e
o alvo. Preserve os bytes entre checkouts (por exemplo, `*.mika text eol=lf`
e `*.crs text eol=lf` no `.gitattributes` do seu projeto, se você junta
checkouts Windows e Linux). Os testes comparam o lock e o executável byte
a byte em duas pastas separadas, tanto para ELF Linux quanto para PE Windows.
