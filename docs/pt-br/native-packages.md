# Pacotes para AOT nativo

[English](../en/native-packages.md)

O compilador nativo é a rota principal do Mikasa. Pacotes escritos em Mikasa são compilados pelo Astra a partir das fontes; bibliotecas Rust compatíveis podem ser conectadas por um adaptador nativo explicitamente compilado, sem traduzir o aplicativo para Rust.

## Duas origens de pacotes

| Origem | O que é baixado | Uso no AOT nativo |
| --- | --- | --- |
| GitHub (Mikasa) | Uma revisão imutável do código-fonte | Importe funções públicas Mikasa; o compilador nativo verifica o subconjunto de linguagem suportado. |
| Registro Cargo (Rust) | Uma árvore de dependências com versões travadas | Use um adaptador ABI nativo confiável; o aplicativo permanece código de máquina Mikasa. |

Baixar e executar um pacote são operações diferentes. O download não deve executar scripts de build nem código do aplicativo. Compilar um adaptador Rust confiável pode executar scripts de build do Cargo e macros procedurais: revise dependências e adaptador antes de compilar. Serviços nativos e chamadas de bibliotecas dinâmicas não são sandboxes do sistema operacional.

## Instale bibliotecas nativas Mikasa do GitHub

Um pacote fonte é um repositório GitHub contendo um `lib.mika` público (ou outro
arquivo de entrada). Exemplo real do repositório Mikasa, fixado em um commit conhecido (para sua própria biblioteca, troque o link e a entrada):

```sh
mikasa package add math https://github.com/liy77/mikasa --rev a5aaa87a0855a853ccf91ec43e2693042dce4893 --entry examples/mikasa/multifile/math.mika
mikasa package list
```

Por padrão, o primeiro add resolve HEAD uma vez e fixa o SHA completo de 40
caracteres do commit Git. Use `--rev SHA_COMPLETO_DO_COMMIT` para escolher uma
revisão imutável específica. Repetir add para o mesmo alias mantém sua revisão;
remova e adicione intencionalmente para trocar de versão. Versione
`mikasa-packages.lock` junto ao projeto. Em outra cópia, restaure exatamente
esses fontes com `mikasa package install`.

Esse pacote exporta `dobro(n: int)`, que pode ser usado no seu programa nativo comum:

```mika
import { dobro } from "pkg:math"

func main() {
    println(dobro(21))
}
```

```sh
mikasa run main.mika
mikasa build main.mika
```

A instalação exige Git no PATH e acesso HTTPS ao repositório público indicado;
a compilação nunca baixa fontes implicitamente. O cache compartilhado fica em
`~/.mikasa/cache/source-packages` (altere com `MIKASA_PACKAGE_CACHE` absoluto),
com uma cópia dos fontes por repositório e revisão, sem clone em cada projeto.
O lock registra repositório, revisão, entrada e SHA-256 dos fontes extraídos.
Alteração do cache ou ausência da cópia impede a compilação.
`mikasa package remove math` altera apenas o lock do projeto e mantém o cache
compartilhado para outros projetos.

O download usa fetch temporário bare, sem checkout, hooks, prompt de credenciais,
submódulos, configuração Git herdada ou scripts de terceiros. O Git solicita primeiro apenas metadados do commit e da árvore, depois os blobs .mika em lote. São mantidos somente fontes UTF-8 regulares (2 MiB por arquivo, 16 MiB no cache da revisão, até 2048 arquivos). Um servidor sem suporte a filtro é rejeitado. Um teste Git local confirmou que assets não foram baixados. O exemplo acima também foi instalado pelo GitHub real e executado como ELF nativo: retornou 42 (ELF independente de 674 bytes). Um segundo projeto reutilizou a mesma revisão sem rede; o cache permaneceu com 408 fontes e 979,4 KiB (1.002.896 bytes lógicos).
Isso não autentica o autor nem garante que o código seja confiável. Revise os
fontes fixados antes de compilar/executar: AOT e VM não são sandbox. Imports
internos devem permanecer na cópia ou usar bibliotecas embutidas. Dependências
entre pacotes, imports externos Rust/Cargo/Wasm, artefatos owned, source locks
nativos e geração Rust ainda não fazem parte desse perfil. O suporte nativo
depende da operação.



## Baixar bibliotecas Cargo

`@cargo/` é o seletor do instalador, não uma exigência para os imports de arquivos Rust locais. A sintaxe de importação por caminho é descrita na [ponte Cargo](astra-cargo-bridge.md). A ligação nomeada abaixo é um perfil de adaptador nativo explícito.

O instalador `@cargo/` baixa a crate e a árvore de dependências verificadas para o cache global do Cargo. Não compila nem copia o código-fonte para o projeto.

```sh
mikasa init
mikasa install @cargo/libm@0.2.16
mikasa cargo fetch --offline
```

A versão completa fixa uma revisão; uma dependência sem versão escolhe uma versão resolvida e grava o lock. Se for necessário escrever um intervalo com `^` ou outros caracteres especiais, proteja o argumento com aspas. A restauração usa o lock; `--offline` só usa o cache existente e falha se faltar uma dependência. O Cargo deve estar instalado para esse fluxo, mas não para compilar projetos Mikasa puros com Astra. Versione `.mikasa/cargo/Cargo.toml` e `.mikasa/cargo/Cargo.lock` junto com `properties.kson` e `properties.lock`. O lock Cargo cobre também dependências transitivas. Esses arquivos são metadados pequenos; não há um `target` por crate. O cache fica em `CARGO_HOME` (normalmente `~/.cargo`); uma falha não substitui os locks existentes.

### Medição do cache

Em Linux x86-64, uma instalação real da crate `itoa@1.0.17` pelo registro crates.io levou 8,34 s na primeira vez (incluindo atualização do índice e rede). A restauração offline no mesmo projeto levou 74,73 ms; em um segundo projeto, 68,99 ms. O total de arquivo `.crate` e fontes extraídos permaneceu **65,1 KiB**, com uma única cópia de cada. Os tempos são dessa máquina e dessa crate, não uma promessa para qualquer rede ou pacote.

Use `mikasa cargo remove @cargo/libm` (ou `mikasa remove @cargo/libm`) para tirar a dependência do projeto sem limpar o cache compartilhado. Isso não desinstala um adaptador nativo registrado separadamente.

## Chamar uma biblioteca Rust pelo AOT

O download **não** muda a ABI Rust, e não inventa funções exportadas. Para usar uma crate no AOT de serviços, compile uma pequena biblioteca `cdylib` Rust confiável que declare suas funções `extern "C"` e descreva a ABI em `exports.json`. O Astra compila o aplicativo em Mikasa diretamente para PE ou ELF; apenas o adaptador depende de Cargo. Interfaces com escalares homogêneos i32, i64, f32 e f64, de 0 a 3 argumentos, são suportadas. Tipos Rust arbitrários, referências, structs e generics precisam de um adaptador explícito; AOT independente não carrega essas bibliotecas.

O [exemplo completo com libm 0.2.16](../../examples/native/cargo-libm/) já inclui o adaptador, contrato JSON e `Cargo.lock`. Na pasta do exemplo, depois de revisar os arquivos e baixar a dependência, use:

```sh
mikasa init
mikasa install @cargo/libm@0.2.16
mikasa cargo bind @cargo/libm --manifest adapter/Cargo.toml --exports exports.json --trust
mikasa run --backend native --services main.mika
```

```mikasa
import { sqrt_libm, pow_libm } from @cargo/libm
func main() {
    println(sqrt_libm(1764.0)==42.0)
    println(pow_libm(2.0,6.0)==64.0)
}
```

`--trust` autoriza a compilação do adaptador e de suas dependências, não é um mecanismo de sandbox. A importação apenas resolve o módulo instalado para o SO e arquitetura correspondentes; não executa Cargo. O cache de build e as bibliotecas compiladas ficam compartilhados em `CARGO_HOME/mikasa-native-adapters`; o projeto conserva um pequeno módulo de importação. A biblioteca escolhida pelo adaptador tem nome baseado em SHA-256, conferido antes da primeira carga. Código nativo continua tão privilegiado quanto o processo anfitrião.

No exemplo real de `libm`, o executável AOT ELF x86-64 gerado tinha **7,25 KiB** (7.422 bytes) e o adaptador Rust compartilhado **407,10 KiB** (416.872 bytes). O broker Astra também é necessário; esses tamanhos não representam o SDK inteiro. O caminho Windows precisa de um adaptador compilado para Windows e ainda não foi executado neste teste.

Para atualizar ou remover o vínculo, use `mikasa cargo unbind @cargo/libm`; o comando apaga somente o wrapper gerado do alvo atual, sem apagar a biblioteca compartilhada nem o cache. Depois, `bind` pode ser executado novamente com o novo adaptador revisado.

## Espaço em disco e reprodução

Mantenha os locks de pacotes no projeto. Arquivos-fonte e crates do registro pertencem a um cache compartilhado, sem duplicar dados em cada aplicativo. Uma instalação em cache não precisa baixar novamente os objetos inalterados. O tempo do primeiro download depende da rede e do tamanho das dependências; compilar adaptadores binários é uma operação separada.

A compilação nativa não deve silenciosamente baixar um pacote ausente, recompilar um adaptador ou recorrer ao Rust gerado. Dependências ausentes ou incompatíveis devem resultar em diagnóstico.
