# Lifetimes de entrada no Astra

[English](../en/astra-lifetimes.md)

Declare um lifetime no cabeçalho e use seu nome nas referências dos
parâmetros. A chamada não precisa repetir o nome: ele é determinado pelos
empréstimos locais.

```mikasa
func<'a> int read(value: &'a int) {
    return *value
}

func<'a> increment(value: &'a mut int) {
    *value += 1
}

func main() {
    mut value = 41
    increment(&mut value)
    println(read(&value))
}
```

O compilador valida que o lifetime é declarado no cabeçalho e usado em um
parâmetro. Depois, AOT, JIT e VM verificada passam pelas regras já usadas
para empréstimos locais: o nome do lifetime não permite sobrepor um
empréstimo exclusivo a outro empréstimo do mesmo dono. Uma [projeção de fatia](astra-slices.md) pode devolver uma janela do único vetor de entrada sem transferir a propriedade.

Este recorte aceita lifetimes de entrada para referências escalares
(`int`, `bool`) e empréstimos compartilhados dos vetores escalares já
suportados. Podem ser combinados com parâmetros de tipo, na ordem
`func<'a, T>`. Outros retornos de referências, lifetimes em campos ou aliases
de tipo, relações `'a: 'b`, `'static`, `'_` e parâmetros de vetor
mutáveis com lifetime explícito ficam fora deste recorte.

O transpilador preserva o lifetime na assinatura Rust. `astra run` executa os exemplos escalares e grava argumentos mutáveis de volta. Para as regras verificadas de empréstimo, use `astra run --owned`, `astra jit` ou compile com
`astra build --native`. Veja
[named_lifetimes.mika](../../examples/mikasa/named_lifetimes.mika).

## Omitir o lifetime de uma fatia retornada

```mika
func &[int] window(v: &Vec<int>, lo: usize, hi: usize) {
    return &v[lo..hi]
}
```

O Astra infere que a fatia empresta `v`: a função precisa de uma única
entrada compartilhada `Vec<int>` ou `Vec<bool>`, os demais parâmetros
devem ser inteiros e o retorno deve ser uma faixa dessa mesma entrada.
`astra run` avalia a janela devolvida. Na VM verificada, no JIT e no AOT, o empréstimo vai até o último uso da
fatia; mover ou modificar o vetor antes disso é erro. Não há cópia dos
elementos. O transpilador emite a assinatura Rust sem anotações. Omitir
o lifetime não permite devolver dados de um vetor local nem retornar
referências arbitrárias.

[Exemplo executável](../../examples/mikasa/inferred-window.mika).

## Escolher entre duas entradas emprestadas

```mika
func &[int] choose(a: &Vec<int>, b: &Vec<int>, first: bool, end: usize) {
    if first { return &a[0..end] } else { return &b[0..1] }
}
```

As duas entradas precisam ser vetores compartilhados do mesmo tipo, `int`
ou `bool`. Um parâmetro booleano seleciona um intervalo semiaberto. A VM
verificada, o AOT e o JIT conferem o intervalo escolhido, mas mantêm
**ambos** os vetores emprestados até o último uso da fatia. Uma chamada
como `parte = choose(a, b, true, 2)` também pode inferir os empréstimos
dos argumentos. O transpilador escreve um lifetime compartilhado na
assinatura Rust que gera, não no código Mikasa. Isso ainda não é inferência
geral para retornos arbitrários de referências ou fatias mutáveis.

[Exemplo executável](../../examples/mikasa/conditional_borrowed_slice.mika).
