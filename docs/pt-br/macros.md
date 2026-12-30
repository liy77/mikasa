# Macros declarativas

[English](../en/macros.md)

Macros são modelos de código definidos em Mikasa. O compilador expande os modelos antes de analisar tipos, efeitos e gerar código. A mesma definição funciona na tradução Rust e na Astra VM, VM com ownership, JIT e AOT nativo, dentro do subconjunto aceito por cada backend. Não há intérprete de macro externo, execução de código arbitrário em compilação ou dependência de `macro_rules!` do Rust.

## Primeira macro

Declare uma macro fora das funções. O nome é seguido por parâmetros tipados e um corpo de modelo entre chaves. Use `nome!(...)` para invocar e `$parametro` para inserir o argumento.

```mika
macro square(x: expr) { $x * $x }

func main() {
    println(square!(2 + 3))
}
```

Resultado: `25`. Argumentos `expr` são inseridos entre parênteses para preservar precedência. A expansão duplica a expressão; se ela tiver efeitos, eles ocorrem a cada uso. Para avaliar uma expressão uma única vez, use uma variável local higiênica como no exemplo seguinte.

## Parâmetros e chamadas

| Tipo | Aceita |
| --- | --- |
| `expr` | Uma expressão Mikasa válida, inserida entre parênteses. |
| `ident` | Um identificador, sem operadores ou caminhos qualificados. |
| `block` | Um bloco delimitado por chaves, com o conteúdo preservado. |
| `tokens` | Um fragmento não vazio de tokens balanceados, com análise semântica posterior. |

Use `parametro: tipo...` somente no último parâmetro para aceitar zero ou mais argumentos separados por vírgula. Os delimitadores `()`, `[]`, `{}` podem ser aninhados. Uma vírgula final é permitida. Ângulos genéricos não são delimitadores de argumentos especiais; se um trecho contém vírgulas de tipo não agrupadas, inclua-o em um delimitador adequado quando a gramática aceitar.

## Higiene explícita e avaliação única

`$$nome` gera um identificador fresco, determinístico e distinto dos demais identificadores do arquivo. Todas as ocorrências de `$$nome` na mesma invocação apontam para a mesma variável. Chamadas diferentes não compartilham a variável. Use `$$` para nomes de temporários da macro; `nome` sem esse marcador continua sendo um nome literal e pode referenciar deliberadamente o contexto do chamador. O parâmetro `ident` também permite modificar uma variável do chamador intencionalmente.

```mika
macro double_once(target: ident, value: expr) {
    mut $$temporary = $value
    $target = $$temporary + $$temporary
}

func main() {
    mut total = 3
    mut temporary = 99
    double_once!(total, total + 1)
    println(total)
    println(temporary)
}
```

Resultado: `8` e `99`. O identificador do modelo não captura a variável `temporary` do chamador. A expressão `total + 1` é avaliada uma vez.

## Variádicos, repetição e múltiplas regras

Dentro do modelo, `repeat(valores) { ... }` expande seu conteúdo uma vez por argumento da lista variádica. `$valores` dentro da repetição representa o elemento atual. Fora da repetição, `$valores` encaminha todos os elementos separados por vírgula. Se um nome fresco já existe antes da repetição, ele continua sendo o mesmo; nomes frescos introduzidos em cada iteração são distintos. Repetições aninhadas não são aceitas.

```mika
macro accumulate(target: ident, values: expr...) {
    repeat(values) { $target += $values }
}

macro choose(a: expr) { $a }
macro choose(a: expr, b: expr) { $a + $b }

func main() {
    mut total = 0
    accumulate!(total, 1, choose!(2, 3), 4)
    accumulate!(total)
    println(total)
}
```

Resultado: `10`. É possível declarar regras com o mesmo nome e padrões de parâmetros diferentes. A resolução prefere aridade fixa à variádica, depois parâmetros mais específicos (`ident`/`block`, depois `expr`, por fim `tokens`). Empates ou nenhuma regra adequada são erros, e regras duplicadas são rejeitadas. A expansão de chamadas de macro aninhadas ocorre antes de testar os argumentos da chamada externa.

```mika
func int sum3(a: int, b: int, c: int) { return a + b + c }
macro forward(values: tokens...) { sum3($values) }

func main() {
    println(forward!(1, 2, 3))
}
```

O encaminhamento variádico acima corresponde a `sum3(1, 2, 3)` e imprime `6`; o backend valida a assinatura da função gerada.

## Gerar funções e blocos

```mika
macro define(name: ident, body: block) {
    func int $name() $body
}

macro when(condition: expr, body: block) {
    if $condition $body
}

define!(answer, { return comptime(3 * 7) })

func main() {
    when!(answer() == 21, { println("ok") })
}
```

Resultado: `ok`. `define!` gera uma função no escopo do arquivo. `when!` gera controle de fluxo normal. `comptime` é avaliado após a expansão da macro. É possível gerar atributos de declarações válidos, inclusive anotações de capacidade, mas a macro não ignora as verificações do backend. Segredos, I/O, rede e operações unsafe continuam sujeitos às regras normais.

## Configuração por backend

```mika
#[config(backend = "native")]
macro backend_value() { 1 }

#[config(not(backend = "native"))]
macro backend_value() { 2 }

func main() {
    println(backend_value!())
}
```

Primeiro, o compilador seleciona declarações `#[config]`; macros de alvos desativados não são expandidas. Em seguida expande macros, seleciona configurações emitidas e avalia `comptime`. O exemplo retorna 1 no AOT nativo e 2 nos demais backends.

## `cat!` embutido

`cat!` junta qualquer quantidade de expressões de texto. Vale em todo arquivo e não precisa de declaração. Um arquivo que define o próprio `macro cat` mantém essa definição.

```mika
func main() {
    println(cat!("Nexus", " ", "LLM"))
}
```

Resultado: `Nexus LLM`. Zero argumentos produzem um texto vazio. Cada argumento é avaliado uma vez, em ordem. A expansão usa o `+` de texto, então a mesma chamada funciona no AOT nativo, na VM e no backend Rust.

## Diagnósticos e limites

```mika
macro require_name(name: ident) { $name }

func main() {
    require_name!(1 + 2)
}
```

A chamada acima é inválida: `ident` não aceita uma expressão. O erro de macro aponta para o intervalo original da invocação (em bytes UTF-8). A declaração inválida ou a referência a parâmetro desconhecido também aponta para o código original. A API `macros::Expansion::original_span` permite mapear diagnósticos do texto expandido para a origem. Diagnósticos posteriores de `comptime` ou tipos podem se referir ao texto expandido; a AST conserva esse texto para verificação.

Limites por arquivo: 128 regras; 32 parâmetros; 256 argumentos por chamada; 64 KiB por argumento/modelo; 128 delimitadores aninhados; 32 níveis de expansão recursiva; 1.024 invocações; 8 MiB de fonte expandida e 32 MiB de trabalho de expansão. Macros recursivas são interrompidas ao atingir o limite, sem executar código externo.

As definições são locais ao arquivo e podem ser usadas antes da declaração. Não há exportação/importação de macros entre arquivos, macros procedurais, introspecção semântica, concatenação de tokens, criação de novas macros por expansão, repetição aninhada ou interpolação de parâmetros dentro de literais/atributos. Comentários, literais, atributos e macros existentes que não tenham regra declarada permanecem intocados pela expansão. O texto literal de um modelo não é automaticamente higiênico: use `$$` para nomes internos. Uma macro pode criar código que o backend não suporta; nesse caso, o compilador rejeita esse código.

## Exemplo completo e execução

O arquivo [declarative_macros.mika](../../examples/native/declarative_macros.mika) combina todas as técnicas e imprime cinco verificações `true`.

```sh
astra run examples/native/declarative_macros.mika
astra run --owned examples/native/declarative_macros.mika
astra jit examples/native/declarative_macros.mika
astra build --native examples/native/declarative_macros.mika -o macros.exe
mikasa build --backend rust examples/native/declarative_macros.mika
```

Execute o binário nativo produzido (use um nome sem `.exe` em Linux). JIT requer o recurso `jit`. A tradução Rust gera o projeto Cargo; compile/execute o Rust gerado como de costume. Não há substituição de backend quando a expansão ou compilação encontra um erro.


Veja também [metaprogramação em tempo de compilação](metaprogramming.md), com constantes, asserções e introspecção estática.
