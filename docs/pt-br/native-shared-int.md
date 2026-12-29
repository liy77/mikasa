# Compartilhamento e empréstimo verificado de inteiros (@rc, @cell, @borrow)

[English](../en/native-shared-int.md)

Os três módulos nomeados oferecem o mesmo serviço AOT hospedado e exportam
`RcInt`, `WeakInt`, `CellInt`, `RefCellInt`, `IntBorrow` e `IntAccess`.
O estado i64 gerenciado é real, sem ponteiros brutos. No backend de Rust gerado
Rust/Cargo, os mesmos nomes de módulos importam os tipos reais de
`std::rc`, `std::cell` e `std::borrow`. As classes de inteiros formam
um subconjunto deliberadamente distinto: não são Rc, RefCell e Borrow/Cow
genéricos do Rust, Weak genérico, RAII automático ou atomics de memória compartilhada.

```mikasa
import { RcInt } from @rc
import { RefCellInt } from @cell
import { IntBorrow } from @borrow
func main() {
    a = RcInt::new(7)
    b = a.retain()
    println(b.strong_count())
    a.close()
    b.close()
    cell = RefCellInt::new(1)
    w = cell.borrow_mut()
    w.set(10)
    w.close()
    r = cell.borrow()
    result = r.read()
    println(result.value)
    r.close()
    cell.close()
}
```

Use `mikasa run --services main.mika`. A VM Astra e o AOT x86-64 hospedado
compartilham o mesmo registro do host. Não é uma imagem nativa independente.
O Rust gerado comum não substitui silenciosamente estes tipos. Cada token
pertence ao registro da sua execução; é um inteiro positivo, nunca endereço.

| Classe | Operações |
| --- | --- |
| RcInt | new(value), retain(), strong_count(), read(), close() |
| CellInt | new(value), read(), set(value), replace(value), close() |
| RefCellInt | new(value), borrow(), borrow_mut(), close() |
| IntBorrow | read(), set(value) (apenas empréstimo mutável único), close() |
| IntAccess | status e value; value só é significativo quando status == 0 |

new/retain/borrow bem-sucedidos retornam classe com status() == 0 e valid() ==
true. retain() cria proprietário distinto e incrementa a contagem. Atribuição
comum copia o mesmo token: fechar uma cópia invalida ambas, sem decremento
duplicado. Fechar o último proprietário de Rc libera a alocação. CellInt
armazena i64 copiável; replace devolve o valor anterior e só modifica após
validar a saída. RefCellInt permite vários empréstimos compartilhados ou um
único empréstimo mutável; fechar o proprietário falha enquanto houver
empréstimo ativo. Feche explicitamente todos os empréstimos e proprietários.
Os identificadores crescem monotonicamente e não são reutilizados. O registro
é liberado ao encerrar a execução. Não são ponteiros entre processos nem RAII;
não compartilhe tokens entre sessões distintas.

Códigos: 0 sucesso; -1 inválido; -2 token obsoleto; -3 tipo incorreto ou
mutação via empréstimo compartilhado; -4 conflito de empréstimo ou
proprietário com empréstimo ativo; -5 limite; -6 espaço inválido na saída.
Limites de 128 objetos e 512 tokens ativos. A leitura separa status de todo
valor i64, inclusive negativos, sem confundir erro com dado. Não há
exposição de memória arbitrária do host.
Veja o [exemplo](../../examples/native/shared_int_example.mika).

## Referências fracas

RcInt.downgrade() devolve um WeakInt, token que não mantém o valor.
retain() cria outro token fraco; strong_count() retorna zero depois que
o último proprietário forte fecha, alive() é falso, e upgrade() falha
com RcInt de status -2. Enquanto o valor vive, upgrade() cria um novo
proprietário forte. WeakInt.valid() verifica o token, não o valor.
close() libera o token; feche-o mesmo após a expiração. Um token fraco
não lê nem modifica o i64 diretamente. O ID nunca é reutilizado.

Veja a [regressão de ciclo de vida](../../examples/native/shared_weak_example.mika).
