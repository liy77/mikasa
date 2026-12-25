# Lifetimes opcionais e empréstimos no Mikasa

[English](../en/astra-lifetimes.md)

Na maior parte dos casos você pode omitir os **nomes** dos lifetimes no Mikasa. O compilador infere até quando um empréstimo suportado é necessário e, no retorno restrito de fatias, qual entrada possui o armazenamento. Também é possível escrever um nome explícito, como `'a`, quando isso torna a assinatura mais clara. Opcional não significa sem verificação: nos perfis nativo, JIT e VM com ownership verificado, não é permitido continuar usando uma referência depois que seu dono foi movido, destruído ou emprestado de forma incompatível.

## Comece pelo ownership, não pela sintaxe de lifetimes

| Forma | Significado no subconjunto nativo verificado |
| --- | --- |
| `v: Vec<int>` | Dono do vetor. Passar ou atribuir por valor transfere ownership. |
| `&v`, parâmetro `&Vec<int>` ou `&int` | Empréstimo compartilhado para leitura. O dono continua responsável pelo armazenamento. Leituras compartilhadas compatíveis podem coexistir. |
| `&mut v`, parâmetro `&mut int` ou `&mut Vec<int>` suportado | Empréstimo exclusivo de um local mutável; acessos incompatíveis ficam proibidos até o empréstimo terminar. |
| `'a` | Nome opcional de uma região de lifetime na assinatura, não um valor, alocação ou temporizador em runtime. |

Uma região de lifetime representa quais usos da referência são válidos enquanto o dono continua vivo. O verificador acompanha os caminhos do fluxo de controle, inclusive próximas iterações de laços. Por isso, o empréstimo pode terminar no último uso alcançável antes do final do bloco. Nomear um lifetime não prolonga o armazenamento nem ignora ownership e exclusividade.

### Dois tipos de inferência

Omitir o nome do lifetime é diferente de omitir o operador de empréstimo na chamada. O tipo do parâmetro continua dizendo se a função lê, modifica ou recebe um valor. Quando a assinatura suportada é conhecida e o argumento é uma variável local nomeada, o compilador pode inserir o empréstimo adequado.

```mikasa
func int read(n: &int) {
    return *n
}

func bump(n: &mut int) {
    *n += 1
}

func main() {
    mut n = 41
    bump(n)
    println(read(n))
}
```

Saída: `42`. Equivale a `bump(&mut n)` e `read(&n)`. O parâmetro mutável exige um local mutável do chamador; ele não modifica uma cópia que será descartada. No perfil escalar verificado, a atualização é gravada de volta no retorno. Um operador explícito incompatível não é corrigido silenciosamente. Não se trata de inferência arbitrária sobre funções desconhecidas ou expressões temporárias.

Para vetores suportados, `&Vec<int>` lê o vetor existente, enquanto `&mut Vec<int>` o modifica sem transferir o dono. Parâmetros exclusivos escalares ou de vetor têm restrições adicionais (no máximo um por função, sem um resultado separado, neste perfil). Veja [Ownership](astra-ownership.md).

## O último uso importa

```mikasa
func main() {
    mut points = 9
    shown = &points
    println(*shown)    // last use of shown
    points += 1       // permitted: that loan is over
    println(points)
}
```

Saída: `9` e depois `10`. Não é preciso abrir blocos extras. Se a escrita ocorresse **antes** de `println(*shown)`, o compilador verificado a rejeitaria. Um laço pode manter um empréstimo ativo porque a próxima iteração ainda usa a referência. O verificador considera os ramos e caminhos de execução possíveis.

Para vetores, o mesmo princípio impede realocar, modificar, mover ou destruir o dono enquanto uma fatia emprestada ainda estiver em uso. Após o último uso da fatia, o crescimento é novamente permitido. Veja também [diagnósticos de empréstimo](borrow-explain.md).

## Lifetimes com nomes explícitos

A anotação opcional lembra a do Rust, mas segue a sintaxe de funções do Mikasa. Declare o nome depois de `func` e use-o na referência externa de entrada. A chamada infere o lifetime pelas referências reais; não recebe um argumento de lifetime via turbofish.

```mikasa
func<'a> int read(value: &'a int) {
    return *value
}

func<'slot> increment(value: &'slot mut int) {
    *value += 1
}

func main() {
    mut value = 41
    increment(&mut value)
    println(read(&value))
}
```

Saída: `42`. O perfil verificado aceita lifetimes nomeados nas referências escalares suportadas (`int`, `bool`), referências compartilhadas de vetores suportados e especializações genéricas compatíveis. Por exemplo, `func<'scope, T> bool tagged(_value: &'scope T, flag: bool) { return flag }` pode ser instanciada com um tipo suportado, como `int`. Lifetimes vêm antes dos parâmetros de tipo; cada nome deve ser declarado e usado em pelo menos uma referência de entrada; são aceitos até oito lifetimes de entrada. O nome nunca torna válidos dois empréstimos incompatíveis do mesmo local.

## Omitir o lifetime de uma fatia retornada

A referência que pode escapar da função neste perfil é uma fatia compartilhada com origem comprovada em um vetor emprestado de entrada. O compilador pode inferir essa origem pela assinatura e pelo corpo da função.

```mikasa
func &[int] window(src: &Vec<int>, lo: usize, hi: usize) {
    return &src[lo..hi]
}

func main() {
    mut samples: Vec<int> = [10, 20, 30, 40]
    part = window(samples, 1, 3)
    println(part[0])
    println(part.len())
    samples.push(50)
    println(samples.len())
}
```

Saída: `20`, `2`, `5`. O intervalo inclui o início e exclui o fim. Nos backends verificados, a fatia mantém `samples` emprestado até seu último uso. Ela não transfere ownership nem copia elementos nesses backends; os acessos são verificados pelo tamanho da fatia, não apenas pelo tamanho do vetor.

Para essa projeção de origem única, a função possui exatamente um parâmetro compartilhado `Vec<int>` (ou `Vec<bool>`) e os demais argumentos, se existirem, são inteiros. O corpo consiste em um único retorno de faixa daquela entrada, com limites dados por literais inteiros ou nomes de parâmetros inteiros. Os tipos de elemento da entrada e saída devem coincidir. Os limites são verificados na criação, inclusive em fatias vazias. O resultado é utilizado diretamente em uma variável local (não fica armazenado em struct nem é retornado novamente como referência arbitrária).

Se preferir tornar a relação visível na assinatura, use um lifetime nomeado para a mesma projeção:

```mikasa
func<'a> &'a [int] window(src: &'a Vec<int>, lo: usize, hi: usize) {
    return &src[lo..hi]
}
```

Quando a única entrada já tem o nome `'a`, também é possível omitir o nome redundante da saída: `func<'a> &[int] window(src: &'a Vec<int>, lo: usize, hi: usize)`. O compilador verificado comprova que entrada e saída têm a mesma origem. O backend Rust preserva os nomes explícitos e emite uma assinatura Rust com lifetime elidido na versão sem nome de origem única. Não existe, por isso, um ABI geral para referências retornadas arbitrariamente.

## Escolher entre duas entradas emprestadas

Um parâmetro booleano pode selecionar uma de duas projeções compartilhadas diretas. Esta é uma regra restrita de inferência de múltiplas origens, não inferência geral sobre qualquer fluxo de controle.

```mikasa
func &[int] choose(a: &Vec<int>, b: &Vec<int>, first: bool, end: usize) {
    if first { return &a[0..end] } else { return &b[0..1] }
}

func main() {
    mut a: Vec<int> = [5, 7]
    mut b: Vec<int> = [81]
    part = choose(a, b, true, 2)
    println(part[1])
    a.push(11)
    b.push(82)
}
```

Saída: `7`. São necessários dois vetores compartilhados do mesmo tipo escalar suportado, um parâmetro booleano que escolhe o ramo e limites inteiros quando necessários. Os lifetimes das entradas e da saída ficam omitidos nesta forma condicional. Os argumentos são avaliados uma vez, na ordem da chamada; apenas o intervalo selecionado é verificado.

Apesar de apenas uma faixa ser escolhida em runtime, o compilador verificado mantém conservadoramente **ambos os donos** emprestados até o último uso de `part`. Modificar até mesmo o `b` não selecionado antes desse uso é rejeitado. A saída Rust expressa essa região compartilhada com o nome gerado `'__mika_slice`: as duas entradas e a saída o utilizam. Você não precisa escrevê-lo no código Mikasa.

## O que é rejeitado e por quê

Essas são verificações obrigatórias, não dicas.

```mikasa
func main() {
    mut v: Vec<int> = [1, 2, 3]
    part = &v[0..1]
    v.push(4)          // error: v is still borrowed
    println(part[0])
}
```

Mova o push para depois do último uso de `part`, em vez de tentar alterar o nome do lifetime. Chamar `drop(v)` ou mover `v` para outro dono nessa posição também é rejeitado.

```mikasa
func &[int] bad(src: &Vec<int>) {
    local: Vec<int> = [1]
    return &local[0..1] // error: not a projection of the input
}
```

O armazenamento do dono local não pode escapar na forma de resultado emprestado. Retorne um vetor dono se o chamador precisar conservar dados independentes.

```mikasa
func<'a> change(x: &'a mut int, y: &'a int) {
    *x = *y
}

func main() {
    mut v = 9
    change(&mut v, &v) // error: conflicting loans of the same location
}
```

O nome compartilhado não autoriza acessos exclusivo e compartilhado ao mesmo tempo. O compilador verificado também recusa nomes não declarados, repetidos ou nunca usados em entradas, referências nomeadas aninhadas, `'static` / `'_` explícitos, limites como `'a: 'b`, argumentos de lifetime em chamadas, lifetimes nomeados em campos/classes/métodos/aliases, parâmetros de vetor mutável com nome explícito, retornos de fatias mutáveis e retornos arbitrários de referências escalares. Um parâmetro de vetor mutável sem nome de lifetime é suportado dentro do perfil restrito de chamada exclusiva. São os limites atuais do perfil nativo, não uma promessa de inferência completa de lifetimes do Rust.

## Garantias por backend

| Backend | O que é verificado ou gerado |
| --- | --- |
| AOT nativo (padrão de `mikasa run`), JIT opcional, `astra run --owned` | O mesmo verificador de ownership comprova assinaturas e projeções suportadas, movimentos, empréstimos sobrepostos, último uso alcançável e limites. A projeção nativa de fatia usa o armazenamento do dono existente, sem copiar elementos. |
| VM Astra comum (`astra run` ou `mikasa run --backend vm`) | Executa os exemplos, mas não aplica o modelo completo de ownership verificado. A implementação de faixa atualmente cria um subvetor copiado com armazenamento gerenciado em runtime; não trate o sucesso na VM como prova de empréstimo sem cópia ou aceitação pelo compilador nativo. |
| Rust gerado (`mikasa run --backend rust`) | Emite tipos reais de referências e fatias Rust, preserva os nomes explícitos ou elide/gera regiões nas projeções suportadas. O verificador do Rust valida o programa gerado. O sistema mais amplo de lifetimes/tipos do Rust não implica paridade nativa. |

## Como isso se relaciona com Blood

Blood também reduz o código repetitivo de ownership: o [guia oficial de ownership (v0.0.22)](https://github.com/anomalyco/blood/blob/v0.0.22/docs/guide/ownership.md) descreve inferência de origens e verificação até o último uso, sem parâmetros de lifetime nomeados. A sintaxe de parâmetros distingue leitura (`x: T`), mutação exclusiva (`mut x: T`) e transferência de propriedade (`move x: T`); views retornadas podem carregar origens e usar um limite `from { ... }`. Veja também o [guia atual upstream](https://github.com/anomalyco/blood/blob/dev/docs/guide/ownership.md).

O Mikasa compartilha o objetivo de remover nomes desnecessários de lifetimes e verificar empréstimos estaticamente, mas conserva `&T` / `&mut T` nas assinaturas, nomes explícitos opcionais e suas próprias regras de projeções verificadas. Um parâmetro de vetor por valor no subconjunto verificado Mikasa transfere ownership; não equivale ao parâmetro padrão somente leitura do Blood. A sintaxe geral de origens e views, regras de regiões/arenas e tipos contendo views do Blood não devem ser presumidas como disponíveis no Mikasa. As linguagens possuem limites de implementação diferentes.

## Experimente e verifique

```sh
mikasa run examples/mikasa/automatic_borrowed_slice.mika
astra run --owned examples/mikasa/conditional_borrowed_slice.mika
astra check --native examples/mikasa/named_lifetimes.mika
astra jit examples/mikasa/inferred-window.mika
```

Para JIT é necessário compilar o Astra com a feature JIT opcional. O backend Rust precisa de Cargo e um projeto Mikasa. Mais exemplos executáveis: [lifetimes nomeados](../../examples/mikasa/named_lifetimes.mika), [inferência de origem única](../../examples/mikasa/inferred-window.mika), [empréstimos automáticos](../../examples/mikasa/automatic_borrowed_slice.mika), [projeção nomeada](../../examples/mikasa/borrowed_slices.mika), [fatia condicional](../../examples/mikasa/conditional_borrowed_slice.mika) e [último uso](../../examples/mikasa/borrow-last-use.mika).

A implementação e os testes de aceitação/rejeição estão em [lifetimes.rs](../../crates/astra-vm/src/lifetimes.rs), [testes CLI de lifetimes](../../crates/astra-vm/tests/lifetimes_cli.rs), [testes CLI de fatias](../../crates/astra-vm/tests/slice_cli.rs) e [testes de lifetimes do transpilador Rust](../../tests/transpiler_lifetimes.rs). Guias relacionados: [Ownership](astra-ownership.md), [Fatias compartilhadas](astra-slices.md), [Código mais simples](simpler-code.md), [Segurança dos backends](astra-safety.md).
