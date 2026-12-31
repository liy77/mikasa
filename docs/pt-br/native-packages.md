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

`@cargo/` é o seletor do instalador. No código do aplicativo, importe o arquivo Rust ou a crate local pelo caminho original, sem `@cargo/`.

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

## Imports naturais de Rust no AOT

Um arquivo `.rs` avulso ou uma crate local não precisa de um prefixo especial no código Mikasa. Escreva funções Rust públicas normais, por exemplo `pub fn twice(value: i64) -> i64 { value * 2 }`. O Mikasa gera o adaptador ABI necessário automaticamente a partir das assinaturas suportadas; o programa `.mika` não é transpilado para Rust.

```mikasa
import { twice } from "./helper.rs"
import { square_root } from "./math-crate"
func main() {
    println(twice(21))
    println(square_root(1764.0)==42.0)
}
```

O [exemplo completo](../../examples/native/rust-imports/) contém o arquivo `helper.rs` e a crate interna `math-crate`, que usa `libm` de verdade. Após revisar o código, prepare os adaptadores uma vez:

```sh
mikasa install @cargo/libm@0.2.16
mikasa rust bind ./helper.rs --trust
mikasa rust bind ./math-crate --trust
mikasa run --backend native --services main.mika
```

O resultado esperado é `42` e `true`. Em Linux x86-64, o exemplo foi executado exatamente assim: o ELF do aplicativo tem **7,31 KiB** (7.485 bytes); cada adaptador tem aproximadamente **403,7 KiB** (413.328 e 413.336 bytes). O broker Astra também é necessário. A instalação usa `@cargo/` somente para downloads. O `rust bind` prepara o adaptador nativo verificado, sem exigir JSON de ABI ou wrapper manual. O aplicativo permanece código de máquina Mikasa no AOT hospedado; o compilador não executa Cargo ao encontrar o import. Alterou o Rust ou Cargo.lock? Prepare novamente com `rust bind`.

`mikasa build --trust ARQUIVO` e `mikasa run --trust ARQUIVO` preparam, em um passo, todo adaptador ausente ou desatualizado que o programa importa. Eles baixam as dependências Cargo travadas e compilam o código Rust com os seus privilégios. `mikasa run --trust` também inicia os serviços do host para um programa que usa adaptadores, a menos que `--no-services` ou `services = false` os desligue. Para `@cargo/NOME`, `--trust` instala `adapter/Cargo.toml` com `exports.json` da raiz do projeto quando esse adaptador depende de `NOME`. Funções seguras `pub extern "C"` também são reconhecidas, inclusive as marcadas com `#[no_mangle]` ou `#[cfg_attr(..., no_mangle)]`.

A API automática cobre funções públicas seguras com 0 a 3 argumentos homogêneos e retorno `i32`, `i64`, `f32` ou `f64`. Crates locais e dependências de caminho devem ficar em subdiretórios dedicados do projeto, com lock Cargo existente. Um `.rs` independente deve ser autocontido. Tipos complexos Rust, genéricos, referências e métodos não são convertidos automaticamente. O AOT independente não carrega bibliotecas dinâmicas; essa integração exige os serviços Astra. O código nativo e os scripts de build são confiáveis, não isolados por sandbox; `--trust` é uma autorização explícita.

Em hosts x86-64 compatíveis, um Mikasa compilado com o recurso JIT opcional pode executar o mesmo código preparado com `mikasa run --backend jit main.mika`. O JIT usa o wrapper C-ABI verificado pelos seus serviços nativos; não executa Cargo nem compila Rust ao importar. Antes do preparo ou após uma alteração no código, dependência ou lock, a resolução falha sem executar o aplicativo. Imports diretos pela ponte Rust/Wasm continuam sem suporte no JIT. O adaptador é código nativo confiável do host, não isolado pelo limite de execução do JIT.

### Configure o projeto uma vez

O mesmo exemplo agora inclui as declarações no properties.kson:

```kson
$cargo
    libm = "0.2.16"

$rust_adapters
    helper = "./helper.rs"
    math = "./math-crate"

$runtime
    entry = "main.mika"
    backend = "native"
    services = true
```

Depois de revisar os dois códigos Rust e seus locks:

```sh
mikasa prepare --trust
mikasa run
```

O comando explícito de preparação restaura o grafo de registro pelo cache Cargo compartilhado e conecta as bibliotecas Rust locais declaradas; adicione `--offline` quando as dependências já estiverem em cache. Não reescreve os requisitos declarativos. O runtime configurado seleciona AOT nativo hospedado sem repetir flags. Run, check e build não preparam adaptadores automaticamente. Se uma fonte Rust mudar, execute prepare novamente de forma explícita. Havendo qualquer adaptador declarado, prepare sem `--trust` recusa antes de baixar pacotes ou compilar código. Revise o projeto antes de autorizar serviços do host e desative a autorização com `mikasa run --no-services` se necessário. Consulte [a configuração do projeto](project-cli.md) para todos os campos e a precedência.

Para compilação de adaptadores no Windows/MSVC, o Mikasa prefere caminhos absolutos comuns equivalentes em vez de prefixos especiais e utiliza nomes compactos nos adaptadores gerados. Isso evita falhas do linker do Cargo 1.101 em caminhos típicos, inclusive com espaços. Se um caminho de cache muito profundo ainda causar LNK1181 ou LNK1104, defina `CARGO_TARGET_DIR` para um diretório absoluto curto antes de `mikasa prepare --trust` (ou `mikasa rust bind`). Isso altera apenas a pasta de compilação do Cargo, não o cache de adaptadores verificados nem o lock do projeto.

### Adaptadores personalizados

Para interfaces C-ABI declaradas manualmente, a rota opcional `mikasa cargo bind @cargo/NOME --manifest adapter/Cargo.toml --exports exports.json --trust` continua disponível. Veja o [exemplo avançado com libm](../../examples/native/cargo-libm/), com ELF de 7,25 KiB (7.422 bytes) e adaptador de 407,10 KiB (416.872 bytes), além do broker Astra. Essa rota não é necessária para os imports naturais suportados acima. `mikasa cargo unbind @cargo/NOME` remove apenas o wrapper do alvo, sem limpar cache. Os adaptadores são reutilizados no cache global e verificados por SHA-256 antes de carregar.

## Importação por namespace do projeto

Além de caminhos diretos, a forma `crate::` localiza módulos a partir da raiz do projeto
(o `properties.kson` mais próximo; sem manifesto, o diretório do arquivo de entrada).

```mikasa
import { total } from crate::math::operations
import { calculate } from crate::native::helper
import { score } from crate::native::score
```

O primeiro pode resolver `math/operations.mika`; o segundo, `native/helper.rs`; o terceiro,
uma crate local em `native/score/Cargo.toml`. Também são aceitos módulos `mod.mika` (e os
formatos .crs e .rs correspondentes). Prepare Rust explicitamente antes de executar;
o import não chama Cargo. Caminhos com hífen devem permanecer entre aspas, por exemplo
`"./math-crate"`. O namespace exige segmentos identificadores, imports nomeados e uma
única resolução possível; conflito de candidatos ou caminho que sai do projeto é erro.
A visibilidade `pub(crate)` continua restrita à crate, e funções privadas não são exportadas.
Não é uma implementação de toda a gramática `use` do Rust. Artefatos owned congelados
ainda rejeitam esta forma; mantenha os imports diretos onde necessário.

No exemplo `native/rust-imports`, após `mikasa prepare --trust`, execute
`mikasa run namespace.mika` para testar o import `crate::helper` junto ao caminho direto.

## Espaço em disco e reprodução

Mantenha os locks de pacotes no projeto. Arquivos-fonte e crates do registro pertencem a um cache compartilhado, sem duplicar dados em cada aplicativo. Uma instalação em cache não precisa baixar novamente os objetos inalterados. O tempo do primeiro download depende da rede e do tamanho das dependências; compilar adaptadores binários é uma operação separada.

A compilação nativa não deve silenciosamente baixar um pacote ausente, recompilar um adaptador ou recorrer ao Rust gerado. Dependências ausentes ou incompatíveis devem resultar em diagnóstico.
