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

O transpilador preserva o lifetime na assinatura Rust. Para executar com
verificação no Astra, use `astra run --owned`, `astra jit` ou compile com
`astra build --native`. Veja
[named_lifetimes.mika](../../examples/mikasa/named_lifetimes.mika).
