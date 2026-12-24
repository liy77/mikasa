# Comparações e aritmética verificadas

[English](../en/stdlib-numeric.md)

cmp e num são módulos escritos em Mikasa puro para o int de 64 bits com sinal.
Importe funções pelo nome. Não utilizam recursos do sistema nem crates externos.
Em pacotes com ownership verificado ou lock de fonte nativa, use uma cópia do
módulo no projeto importada por um caminho de arquivo explícito.

```mika
import { min, max, compare, clamp } from cmp
import { checked_add, checked_pow, saturating_mul } from num

func main() {
    println(min(10, 4))
    println(compare(4, 10))
    println(clamp(30, 1, 20).unwrap())
    println(checked_add(20, 22).unwrap())
    println(checked_pow(2, 10).unwrap())
    println(saturating_mul(9223372036854775807, 2))
}
```

## cmp

min e max retornam o menor e maior inteiro. compare retorna -1, 0 ou 1.
clamp retorna Result<int,int> e Err(1) se o limite inferior superar o superior.

## num

checked_add, checked_sub, checked_mul, checked_div, checked_rem, checked_neg,
checked_abs e checked_pow retornam Result<int,int>. Err(1) é overflow, Err(2)
é divisão ou resto por zero, Err(3) é expoente inválido (fora do intervalo de
0 até 4.294.967.295). MIN / -1 e MIN % -1 retornam Err(1).
saturating_add, saturating_sub, saturating_mul, saturating_neg e
saturating_abs retornam o limite representável em caso de overflow.

Rust geralmente usa Option para operações checked; Mikasa usa Result para
preservar o motivo do erro. Os tipos são inteiros com sinal, não uma API
genérica para todos os tipos primitivos. Use match em Ok/Err no subconjunto
nativo, não todos os métodos dinâmicos da VM.

[Exemplo completo](../../examples/mikasa/portable-math.mika).

Os módulos não exigem capacidade de io, arquivos, rede ou processos. O
verificador escalar atual ainda pode rejeitar chamadas com Result ou outras
assinaturas não escalares; isso não significa que toda anotação de capacidade
verificada já é aceita.
