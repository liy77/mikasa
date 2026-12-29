# Operações adicionais em vetores com ownership

[English](../en/astra-vec-mutations.md)

No Mikasa Native Linux/Windows x86-64, na VM com `--owned` e no JIT, os
vetores `Vec<int>` e `Vec<bool>` aceitam também:

- `clear()`: esvazia sem reduzir a capacidade.
- `truncate(n)`: mantém os primeiros `n` elementos. Se `n` for maior
  que o comprimento, não muda nada. Um `n` negativo é erro.
- `swap_remove(i)`: devolve o elemento da posição `i` e preenche essa
  posição com o antigo último elemento, sem manter a ordem. É erro usar
  índice negativo ou fora do comprimento.

Todas exigem um dono mutável ou empréstimo mutável. Elas não desalocam a
capacidade já reservada; o descarte do dono devolve essa memória.

```mika
func main() {
    mut data: Vec<int> = [10, 20, 30]
    println(data.swap_remove(0), data[0]) // 10 30
    data.truncate(1)
    data.clear()
    println(data.is_empty()) // true
}
```

No backend que gera Rust, as chamadas usam diretamente os métodos de
`Vec` do Rust (ex.: `Vec<i64>`). Para um índice ou tamanho em uma variável inteira
assinada, faça a conversão explícita e verificada para `usize`, por
exemplo `usize::try_from(n).expect("índice não negativo")`. Não se
reescrevem métodos de tipos importados de Rust.
