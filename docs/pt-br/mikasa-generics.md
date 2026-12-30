# Funções genéricas no Mikasa e no Astra

[English](../en/mikasa-generics.md)

Uma função pode declarar parâmetros de tipo antes da assinatura:

```mikasa
func<T, U> T first(value: T, _ignored: U) {
    return value
}

func main() {
    println(first::<int, bool>(42, true))
}
```

No Astra, a chamada estática precisa listar seus tipos em `::<...>`. O
compilador cria e reutiliza uma função específica por combinação de tipos.
Ela passa pela verificação normal de assinaturas, ownership, refinamentos
e efeitos antes da emissão nativa ou JIT. Uma função pode chamar outra
função genérica ou a si mesma com os mesmos argumentos de tipo. A VM
confere os argumentos no momento da chamada, e um arquivo `.ast` guarda
as funções já especializadas, sem depender do código-fonte para executá-las.

O subconjunto compartilhado usa `int`/`i64`, `bool`, `string` e `void`.
Ao usar o transpilador Rust, `string` mapeia para `String`; escolha
`&str` ao passar um literal de texto sem alocação no exemplo acima.
No Astra, o valor textual no subconjunto escalar é imutável.

No Astra, são permitidos até quatro parâmetros de tipo por função e 256
combinações por programa. A verificação de tipos e dos efeitos
`Pure<T>`/`IO<T>` é por especialização no AOT/JIT; uma declaração genérica
não usada não gera máquina. Blocos inseguros são rejeitados mesmo em uma
declaração não usada. A análise `#[needs]` rejeita chamadas genéricas que
ainda não consegue verificar. Não há inferência de tipos genéricos,
traits, limites genéricos ou parâmetros const e de lifetime nesse
subconjunto. Estruturas genéricas gerais permanecem fora do backend nativo; a exceção são os [registros phantom](types.md#tipos-phantom-identidade-em-compilação-sem-armazenar-o-marcador) com marcadores exclusivamente de tipo.

Experimente com [generics.mika](../../examples/mikasa/generics.mika):

```sh
astra run examples/mikasa/generics.mika
astra build --native examples/mikasa/generics.mika -o ./generics
astra jit examples/mikasa/generics.mika
mikasa build --backend rust examples/mikasa/generics.mika
```

## Aliases genéricos e vetores

Um alias cria outro nome para o mesmo tipo, sem cópia ou conversão:

```mikasa
type Buffer<T> = Vec<T>
type Word<T> = T
type Entry<T> = (T, bool)
type Table<T> = Vec<Entry<T>>
```

O Astra resolve esses aliases antes de conferir ownership. A disponibilidade
das operações vem do tipo concreto: `Buffer<int>` tem as operações de
`Vec<int>`, e `Table<int>` corresponde ao vetor local de pares suportado pelo
backend verificado. Um alias não adiciona uma representação nova ao heap.
Declarações cíclicas ou com aridade incorreta recebem um erro.

Uma chamada genérica pode usar `Vec<int>`, `Vec<bool>`, `Vec<Vec<int>>`,
`Vec<Vec<bool>>` ou um vetor de pares como `Vec<(int, bool)>`, inclusive sob
um alias transparente. A profundidade e os tipos de elementos fazem parte
da especialização: um vetor de inteiros não vira um vetor de vetores.
Quando a especialização recebe ou devolve um vetor no
backend verificado, o vetor é movido pelo mesmo ABI de um vetor concreto.
Uma variável movida não pode ser lida depois. A VM sem `--owned` confere os
elementos existentes na entrada e na saída de chamadas especializadas,
mas mantém suas regras dinâmicas de ownership. Um vetor vazio não tem
elementos para conferir nesse modo; use `--owned` para verificar seu tipo
declarado e os movimentos, como no AOT/JIT.

Veja [generic_pair_vectors.mika](../../examples/mikasa/generic_pair_vectors.mika)
para um exemplo com as quatro combinações, inclusive `relay::<Table<T>>`
dentro de outra função genérica.

Veja o exemplo executável [generic_aliases.mika](../../examples/mikasa/generic_aliases.mika).
Inferência geral, traits e structs genéricas arbitrárias continuam fora do subconjunto
compartilhado; um alias transparente não é um novo tipo nominal.

## Classes genéricas

No Astra, `class Pair<A, B>` vira uma classe comum para cada combinação de argumentos de tipo. Os argumentos vêm de uma anotação (`pair: Pair<int, string>`), de `Pair::new::<int, string>(...)` ou dos argumentos do construtor. Podem ser `int`, `bool`, `string`, `float` ou um registro. Declare os métodos dentro do corpo da classe e use a instância como tipo direto ou referência a ele. Cada instância passa pelas mesmas verificações de uma classe escrita à mão. Veja [generic-class.mika](../../examples/mikasa/generic-class.mika).
