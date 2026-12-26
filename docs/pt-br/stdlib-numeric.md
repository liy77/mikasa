# Comparações e aritmética verificadas

[English](../en/stdlib-numeric.md)

cmp e num são módulos escritos em Mikasa puro para o int de 64 bits com sinal.
Importe funções pelo nome. Não utilizam recursos do sistema nem crates externos.
Em pacotes com ownership verificado ou lock de fonte nativa, use uma cópia do
módulo no projeto importada por um caminho de arquivo explícito.

```mika
import { min, max, compare, clamp } from @cmp
import { checked_add, checked_pow, saturating_mul } from @num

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

## Escalares de ponto flutuante no nativo direto

O AOT x86-64 do Astra transporta bits IEEE-754 na ABI privada de uma palavra
e emite operacoes SSE2 binary32/binary64. Use `f32` ou `float32` para precisao
simples, `f64` ou `float` para dupla. Literais decimais sem tipo sao f64;
em uma anotacao, argumento, retorno ou operando direito f32, o literal e
arredondado para binary32. Converta valores explicitamente com
`as f32`, `as f64` e `as int`. Divisao por zero em ponto flutuante segue
IEEE, sem o erro fatal da divisao inteira. Aritmetica +, -, *, / e %
truncado, comparacoes, negacao e atribuicoes compostas sao nativas. NaN
segue a semantica IEEE de comparacoes nao ordenadas, inclusive em if.

Metodos sem import: `abs()`, `sqrt()`, `recip()`, `floor()`, `ceil()`,
`round()`, `trunc()`, `is_finite()`, `is_infinite()` e `is_nan()`.
Round arredonda empates para longe de zero.
O subconjunto matematico nativo x87 tambem inclui `sin()`, `cos()`,
`atan()`, `log2()`, `ln()`, `log10()`, `exp2()` e `exp()`.
Os resultados aproximados sao calculados em precisao estendida e
arredondados para o tipo solicitado, sem garantia de equivalencia bit
a bit com Rust/libm. Sin/cos recebem radianos; argumentos finitos com
|x| > 65.536 encerram com diagnostico explicito de limite, em vez de
usar uma reducao de angulo imprecisa. Argumentos trigonometricos nao
finitos produzem NaN. Logaritmos de zero produzem infinito negativo,
entradas negativas produzem NaN; overflow/underflow exponencial
produz infinito positivo/zero.

A conversao float -> int trunca e satura; NaN vira zero. A saida nativa
usa representacao decimal finita exata, nao o formato mais curto do Rust,
e preserva -0, NaN e infinitos.

```mika
func f32 half(value:f32) { return value / 2.0 }
func main() {
    println(half(1.5))
    println(2.0.sqrt())
    println((1.0 / 0.0).is_infinite())
}
```

Compile o [exemplo nativo](../../examples/native/float.mika) com `astra native`
ou `mikasa vm build --native`. Nao ha biblioteca matematica ou formatador
do host. O suporte e escalar; ainda nao inclui vetores de floats, consultas
JSON tipadas de float, reducao trigonometrica sem limite, funcoes adicionais como powf ou
contratos e invariantes genericos de ponto flutuante. O JIT opcional e a VM
mantem seu lane existente baseado em f64; a precisao f32 e fornecida
especificamente no AOT independente.

## Operações inteiras ampliadas

`@num` inclui `wrapping_add`, `wrapping_sub`, `wrapping_neg`,
`wrapping_mul` com aritmética modular signed de 64 bits em complemento
de dois, sem depender de overflow não verificado. `checked_div_euclid`
e `checked_rem_euclid` usam resto não negativo, rejeitando divisor zero
(2) e MIN/-1 (1). `@bits` oferece `leading_zeros`, `trailing_zeros`
(64 para zero), `rotate_left`, `rotate_right` (distâncias módulo 64,
inclusive negativas) e `swap_bytes`. `@cmp` inclui `in_range`
(intervalo inclusivo; invertido retorna false), `compare_bool`.
`@convert` inclui `try_i64`, `try_nonnegative_int`,
`try_nonzero_int` mantendo a representação int signed. `@primitive`
inclui `int_is_zero`, `int_is_odd`, `int_bytes`, `bool_and`, `bool_or`.

```mika
import { wrapping_add } from @num
import { rotate_right } from @bits
func main() {
    println(wrapping_add(9223372036854775807,1))
    println(rotate_right(1,1))
}
```

Saída esperada: `-9223372036854775808` duas vezes. Veja o
[exemplo de conformidade](../../examples/mikasa/portable-text-numeric-expanded.mika).
