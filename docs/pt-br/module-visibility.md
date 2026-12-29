# Visibilidade explícita de módulos

[English](../en/module-visibility.md)

Declarações nomeadas de nível superior em módulos locais Mikasa são privadas
por padrão. Escreva a interface pretendida explicitamente:

```mika
pub func int calculate() { return helper() }
pub(crate) func int internal_api() { return 7 }
private func int helper() { return 42 }
func int another_helper() { return 0 }
```

`pub` permite importar de outro crate; `pub(crate)` permite importar de
um arquivo do mesmo crate do projeto. A raiz é definida pelo
`properties.kson` canônico mais próximo. Sem manifesto, apenas arquivos
irmãos são considerados no mesmo crate. `private` e ausência de modificador
proíbem a importação nomeada de outro módulo. Use importações explícitas,
inclusive com aliases, para consumir a interface pública.

```mika
import { calculate as result } from calculations
func main() { println(result()) }
```

## Acesso a módulos

`import name from module` liga o módulo inteiro a `name`. Leia as exportações com ponto: `name.member`. A mesma forma vale para bibliotecas embutidas e arquivos locais.

```mika
import fs from @fs
func main() { println(fs.exists("notes.txt")) }
```

`fs::exists` é recusado para um alias de módulo, e o `mikasa-lsp` oferece uma correção que o troca por `fs.exists`. `::` continua separando métodos estáticos de classes e variantes de enums, como `Path::join` e `Event::Sleep`.

O Astra valida importações nomeadas locais antes da geração VM/nativa.
Declarações privadas de módulos importados recebem nomes internos por uma
transformação de AST que respeita escopos; os auxiliares continuam acessíveis
às funções públicas do próprio módulo, sem expor os nomes privados para
chamadas externas. Isso não substitui completamente o namespace plano do
Astra: caminhos qualificados, nomes privados repetidos e inclusões textuais
transitivas têm restrições específicas dos backends. Funções públicas ainda
podem ficar visíveis transitivamente no namespace plano; esta implementação
restringe declarações privadas, não todas as regras de namespace. Uma função
privada do arquivo de entrada pode ter o nome de uma função exportada por algum
módulo, desde que a entrada não importe esse nome: cada arquivo continua
chamando a sua. As bibliotecas padrão
mantêm os catálogos explícitos de exportação.
`import("arquivo.mika")` continua sendo inclusão textual de código, não
uma interface de módulo nem uma fronteira de segurança. Visibilidade não
constitui sandbox do SO.

O caminho de geração Rust para módulos preserva a visibilidade das funções,
structs/classes, enums, traits e aliases de tipo nomeados, em vez de promover
todas as declarações. Membros e exports de ABI estrangeira seguem suas regras
próprias.
Projetos legados que dependiam de exportações implícitas devem marcar as
interfaces com `pub` ou `pub(crate)`.

Misturar o mesmo arquivo como inclusão textual e módulo nomeado é
rejeitado. Auxiliares incluídos por um módulo nomeado ficam no seu escopo
léxico; uma inclusão não pode pertencer a escopos de módulos distintos.
Artefatos owned congelados e locks de código-fonte ainda não registram
metadados da fronteira do crate, portanto módulos importados que declaram
`pub(crate)` são recusados nesses perfis em vez de reproduzidos com outra
visibilidade. A VM e a compilação nativa normais usam a fronteira de
projeto verificada.

Modificadores explícitos `private` ou `pub(crate)` em membros são rejeitados no Mikasa comum até a visibilidade de membros ser implementada; não são ignorados como públicos.

O Rust gerado não mescla projetos Mikasa distintos que contêm declarações privadas ao crate em um único crate Cargo. Compile-os separadamente; a recusa evita acesso por caminhos Rust qualificados e importações nomeadas.

A visibilidade do módulo é independente dos exports de ABI estrangeira
solicitados explicitamente. Uma função de nível superior sem modificador,
privada ou visível ao crate pode ter `#[needs(...)]` e uma anotação
`#[js.export]` explícita ou ser selecionada por `mikasa c-lib --export`.
Somente os wrappers de ABI verificados e solicitados são expostos ao Node-API
ou ao C; auxiliares e outras declarações não selecionadas não são exportados
implicitamente. A seleção condicional por `#[config(...)]` ocorre antes da
verificação desses atributos.
