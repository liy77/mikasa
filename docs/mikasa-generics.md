# Funções genéricas no Mikasa e no Astra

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
subconjunto. Estruturas genéricas não passaram a ser suportadas pelo
backend nativo aqui.

Experimente com [generics.mika](../examples/mikasa/generics.mika):

```sh
astra run examples/mikasa/generics.mika
astra build --native examples/mikasa/generics.mika -o ./generics
astra jit examples/mikasa/generics.mika
mikasa build examples/mikasa/generics.mika
```
