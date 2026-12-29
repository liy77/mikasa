# Código mais simples

[English](../en/simpler-code.md)

O Mikasa mantém o que o programa precisa dizer e deixa de fora a cerimônia que o compilador consegue completar. A mesma ideia aparece no `auto` do C++, na inferência sem parâmetros de lifetime nomeados do Blood e numa ligação Mikasa sem palavra extra.

## Inferir o tipo com `auto`

`auto` pede que o tipo venha do valor, como no C++.

```mika
func auto twice(x: int) {
    return x + x
}

func main() {
    auto n = 7
    println(twice(n))
}
```

Isso imprime `14`. `auto n = 7` é uma ligação inteira. `func auto twice` infere o retorno a partir de `return x + x`. Na VM Astra, um parâmetro também pode ser `x: auto`. O backend Rust pede o tipo explícito do parâmetro, porque parâmetros de função em Rust não são inferidos pela chamada.

A atribuição simples continua valendo: `n = 7` infere o tipo sem escrever `auto`. Use `auto` quando quiser deixar a inferência visível, como no C++. O AOT nativo também infere `auto` a partir de métodos, campos de registros, `byte_len()`, `byte_at()` e variáveis de laço em intervalos.

## Emprestar um local nomeado sem repetir `&`

Quando o parâmetro é uma referência, um local nomeado pode ser passado direto. A assinatura fornece o empréstimo.

```mika
func mostrar(pontos: &int) {
    println(*pontos)
}

func somar(pontos: &mut int, extra: int) {
    *pontos += extra
}

func main() {
    mut saldo = 40
    mostrar(saldo)
    somar(saldo, 2)
    println(saldo)
}
```

Isso imprime `40` e depois `42`. `somar(saldo, 2)` grava o valor novo em `saldo`. As formas explícitas `mostrar(&saldo)` e `somar(&mut saldo, 2)` continuam válidas. Veja [ownership](astra-ownership.md).

## Omitir o lifetime de uma fatia

Uma função que devolve uma faixa de um vetor compartilhado não precisa de nome de lifetime. O Astra liga a fatia a essa entrada.

```mika
func &[int] window(src: &Vec<int>, lo: usize, hi: usize) {
    return &src[lo..hi]
}

func main() {
    mut samples: Vec<int> = [10,20,30,40]
    part = window(samples, 1, 3)
    println(part[0])
    println(part.len())
}
```

Isso imprime `20` e `2`. `window(samples, 1, 3)` empresta `samples` porque o parâmetro é `&Vec<int>`. `astra run` avalia a janela. `astra run --owned`, o JIT e o compilador nativo também mantêm o dono emprestado até o último uso da fatia. Veja [lifetimes opcionais](astra-lifetimes.md), com nomes explícitos, limites das projeções verificadas e a diferença das fatias copiadas na VM comum.

## Outras formas curtas

- Strings interpolam com `"${expression}"`.
- `guard` sai cedo quando a condição falha. `defer` executa a limpeza no fim do escopo. O valor retornado é calculado antes dessa limpeza.
- `mikasa test` executa os testes nomeados no mesmo arquivo das funções. Veja [testes](named-tests.md).

[Exemplo de auto](../../examples/mikasa/auto_bindings.mika).
