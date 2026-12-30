# Contratos, invariantes e verificação

[English](../en/checked-programs.md)

Deixe explícitas as condições de entrada, as mudanças de estado e as verificações do código.

## Use um compilador que entenda contratos

A versão oficial `v0.26.12` inclui essa sintaxe. Também é possível compilar `mikasa` e `astra` seguindo as [instruções de build para contratos](INSTALL.md). No checkout atual da branch main, rode os comandos abaixo com os executáveis novos. Se você compilou a partir de uma revisão anterior sem os exemplos, copie os trechos daqui para arquivos `.mika` separados. Confira se o PATH não está puxando outro executável já instalado.

## Contratos de função: requires, ensures e ghost

Um contrato põe as condições de entrada e as promessas da função ao lado da assinatura. O Mikasa confere essas regras enquanto o programa roda, inclusive no modo release. Se uma delas falhar, a chamada falha em vez de retornar um valor normalmente.

### Acompanhe a ordem da chamada

1. **Antes do corpo** `requires { score >= 0 && earned >= 0 }` confere a entrada. Se for falso, o corpo nem começa. Neste exemplo, a cláusula seguinte calcula o auxiliar `expected`.
2. **Durante o corpo** Roda o código normal da função. Ele pode ler os argumentos, mas não o auxiliar ghost. Um `return` antecipado ou no fim produz o resultado que será conferido.
3. **Antes de devolver ao chamador** `ensures { result == expected }` confere o valor em todo retorno normal. Se falhar, a chamada para. Saídas ou outros efeitos que o corpo já produziu não são desfeitos.

### O que ghost faz de verdade

`ghost { expected = score + earned }` dá um nome imutável a um valor usado nas cláusulas seguintes. Ele é calculado uma vez na entrada da chamada, mas não existe como variável no corpo nem no local que chamou a função. Coloque a declaração depois das precondições que tornam o cálculo válido e antes de usá-la em outra cláusula. No exemplo, ela dá um nome ao placar esperado sem tornar a implementação dependente do contrato.

Use a sintaxe com chaves, como nos exemplos, em funções livres, síncronas e não genéricas com parâmetros nomeados. `requires` e `ensures` recebem expressões booleanas. As cláusulas usam um conjunto limitado de operadores escalares puros: não permitem chamadas arbitrárias, impressão, I/O nem mutação. A única chamada aceita é `vetor.len()`: o tamanho de um vetor recebido, medido na entrada, ou do vetor devolvido, com `result.len()`. Na pós-condição, `result` é o valor retornado; `old(parâmetro)` lê a cópia da entrada, que também é o significado de um parâmetro escalar lido direto no contrato. As cláusulas não veem variáveis locais do corpo. A aritmética inteira do contrato (inclusive em `ghost`) detecta overflow até em release.

### Experimente uma chamada válida e duas falhas

```mika
func int add_points(score: int, earned: int)
    requires { score >= 0 && earned >= 0 }
    ghost { expected = score + earned }
    ensures { result == expected }
{
    println("body entered")
    if earned == 0 { return score }
    return score + earned
}

func main() {
    println("${add_points(7, 5)}")
    println("${add_points(7, 0)}")
}
```

[Veja o arquivo completo: contracts-score.mika](../../examples/mikasa/contracts-score.mika)

```sh
astra run examples/mikasa/contracts-score.mika
mikasa run --backend rust --release examples/mikasa/contracts-score.mika
```

`add_points(7, 5)` imprime `body entered` e retorna `12`. `add_points(7, 0)` retorna `7` antes do fim da função; mesmo assim, a pós-condição é conferida.

Numa cópia descartável, troque a primeira chamada por `add_points(7, -1)` e rode de novo. O diagnóstico indica falha em `requires`. Dessa vez não aparece `body entered` e nenhum placar é devolvido.

```mika
func int add_points_with_bug(score: int, earned: int)
    requires { score >= 0 && earned >= 0 }
    ghost { expected = score + earned }
    ensures { result == expected }
{
    println("body entered")
    return score + earned - 1
}

func main() {
    println("${add_points_with_bug(7, 5)}")
}
```

[Veja o arquivo completo: contracts-score-bug.mika](../../examples/mikasa/contracts-score-bug.mika)

```sh
astra run examples/mikasa/contracts-score-bug.mika
mikasa run --backend rust --release examples/mikasa/contracts-score-bug.mika
```

No exemplo separado, um `- 1` colocado de propósito faz o corpo calcular `11` quando o contrato espera `12`. Você vê `body entered` antes do erro de `ensures`. Quem chamou a função não recebe `11`, e o que o corpo já imprimiu continua na saída.

A ideia veio do [Rattle](https://github.com/anthropics/rattle/blob/main/rattle/docs/GUIDE.md#contracts). No Rattle, o material ghost serve às provas formais e não é executado como parte do programa. No Mikasa, a expressão ghost roda para alimentar os contratos, mas fica fora do alcance do corpo. O [`mikasa verify`](mikasa-verify.md) opcional analisa um conjunto separado e limitado de condições estáticas sobre inteiros. Não prova essas pós-condições, o programa todo nem que todos os chamadores respeitam as precondições.

Use a VM comum do Astra ou o Rust gerado pelo Mikasa. As outras rotas estão listadas em [compatibilidade de backends](#backends-e-compatibilidade-ast).

## Compare um campo mutável antes e depois

Use a captura de um campo quando a função altera um placar, um saldo ou outro valor escalar e você quer verificar quanto mudou.

```mika
struct Account { balance: int }

func int credit(account: &mut Account, amount: int)
    requires { amount >= 0 }
    ensures { account.balance == old(account.balance) + amount }
    ensures { result == account.balance }
{
    account.balance = account.balance + amount
    return account.balance
}

func main() {
    mut account = Account { balance: 7 }
    println("${credit(&mut account, 5)}")
}
```

[Veja o código-fonte: contracts-old-field.mika](../../examples/mikasa/contracts-old-field.mika)

Em `ensures`, `old(account.balance)` é uma cópia feita na entrada. Já `account.balance` lê o estado do mesmo objeto após o retorno, inclusive após a limpeza adiada. Nesta versão, use um parâmetro tipado como `&mut` de uma struct comum, não genérica e declarada no mesmo arquivo, com um campo direto `int`/`i64`, `float`/`f64` ou `bool`. Não aceita caminhos aninhados, índices, getters, acesso opcional, troca do objeto inteiro nem campos de structs com `invariant`. Se `ensures` falhar depois de uma escrita, ela não é desfeita.

## Invariantes: proteja os estados válidos

Use `invariant` quando a regra pertence ao tipo, não a uma única função. Neste estoque, a quantidade deve ficar entre zero e a capacidade. A construção e as escritas suportadas verificam o novo estado completo antes de aplicar a alteração.

```mika
// An inventory may be changed only if its new state still satisfies every rule.
struct Inventory {
    quantity: int,
    capacity: int,
    invariant { quantity >= 0 && quantity <= capacity }
}

struct Plain {
    quantity: int,
}

func main() {
    mut inventory = Inventory { quantity: 3, capacity: 5 }
    println("${inventory.try_set_quantity(-1)}")
    println("${inventory.quantity}")
    inventory.quantity = 4
    println("${inventory.quantity}")

    mut plain = Plain { quantity: 7 }
    plain.quantity = 99
    println("${plain.quantity}")
}
```

[Veja o código-fonte: type_invariants.mika](../../examples/mikasa/type_invariants.mika)

Use um literal local com todos os campos ou o `Inventory::new` gerado, na ordem da declaração. Atribuição simples a um campo de uma variável local conhecida é permitida. `set_quantity` é a forma explícita e falha se a regra for falsa. `try_set_quantity` retorna `false` e mantém o estado anterior se a regra for falsa; erros de tipo e de aritmética não são ocultados. Se dois campos precisarem mudar juntos, construa outro valor completo, sem passar por um estado inválido.

Esta versão aceita predicados booleanos puros sobre campos escalares nomeados. Aliases mutáveis de campos, atribuições compostas, espalhamento de campos, construtores personalizados e desserialização que poderia pular as verificações não são suportados. Os nomes gerados `new`, `set_<campo>` e `try_set_<campo>` são reservados no tipo verificado.

## mikasa verify: verifique um trecho sem executá-lo

Use o verificador experimental para investigar divisão por zero, overflow de inteiros e índices de arrays literais. A função selecionada usa condições simples de `requires` para limitar os intervalos do índice e do divisor.

```mika
func int damage_at(index: int, divisor: int)
    requires { index >= 0 && index < 3 && divisor > 0 }
{
    damage = [12, 24, 36]
    return damage[index as usize] / divisor
}

func main() {
    println("${damage_at(1, 2)}")
}
```

[Veja o código-fonte: verify_damage.mika](../../examples/mikasa/verify_damage.mika)

```sh
mikasa verify examples/mikasa/verify_damage.mika --function damage_at
```

O exemplo relata **3 obrigações provadas e 0 em aberto**. Remova `&& divisor > 0` e rode de novo para ver a divisão por zero ficar em aberto. O verificador pode rodar antes da compilação ou no CI: não executa a função, não gera código, não baixa dependências nem substitui os contratos em execução.

Ele só analisa um subconjunto de código linear: funções livres não genéricas, bindings imutáveis e retornos diretos. Usa uma faixa conservadora de inteiros de 32 bits em várias operações, mesmo quando a execução permite valores maiores. Não prova o programa inteiro, a validade de quem chama, `ensures`, laços, UI, imports nem mutações. Sem `--function`, analisa as funções livres do arquivo; sem arquivo, usa a entrada configurada ou `main.mika`. Saída `0`: pelo menos uma obrigação e nenhuma em aberto; `1`: em aberto, fora do subconjunto ou sem obrigações; `2`: erro de uso ou entrada inválida.

## Exemplo MocidaUI: prévia de estoque

Um documento `.mui` descreve janela, view, estado reativo com `signal` e cliques. Nesta prévia, condições nos botões mantêm o número exibido entre 0 e 5. O exemplo separado de estoque em `.mika` mostra a mesma regra de negócio protegida pelo tipo.

```mika
App() {
    name: "Inventory preview"
    width: 480
    height: 300
    mainContent: InventoryPreview
}

view InventoryPreview() {
    mut quantity = signal(3)

    Stack(orientation: vertical, gap: 12, padding: 24) {
        Text("Quantity: ${quantity}", size: 24)
        Stack(orientation: horizontal, gap: 8) {
            Button("-", onClick: { if quantity > 0 { quantity = quantity - 1 } })
            Button("+", onClick: { if quantity < 5 { quantity = quantity + 1 } })
        }
    }
}
```

[Veja o código-fonte: inventory.mui](../../examples/mui/inventory/inventory.mui)

```sh
mikasa check examples/mui/inventory/inventory.mui
mikasa run --backend rust examples/mui/inventory/inventory.mui
```

`mikasa check` valida a sintaxe sem abrir uma janela. `mikasa run --backend rust` precisa de um host `mui-dev` compatível; aponte `MUI_DEV_BIN` para o executável se não for encontrado. Os dois exemplos são independentes: `requires`, `ensures`, `invariant` e `mikasa verify` se aplicam ao Mikasa puro neste guia, não à `view` nem ao manipulador de clique. Um aplicativo com host próprio pode encaminhar ações ao modelo por meio de uma integração implementada à parte. Veja o [guia MocidaUI](mui.md) para configurar o host e o editor.

## Backends e compatibilidade .ast

| Caminho ou formato | O que esperar |
| --- | --- |
| Mikasa com Cargo | Executa contratos, capturas de campos e invariantes por meio do Rust gerado. |
| VM comum do Astra | Executa as verificações, lê v1 legado e v2 comum. Grava v4 para contratos de função (incluindo capturas de campos) e v5 quando houver invariantes. Use um Astra atualizado se o leitor antigo não reconhecer a sintaxe nova. |
| Astra `--owned` / formato v3 | É um pacote de código-fonte com ownership verificado, não bytecode comum. Recusa esses recursos. |
| Mikasa Native e JIT | `requires`, `ensures`, `ghost` e `old(parâmetro)` escalares rodam nos dois backends. Uma verificação falsa interrompe o programa. Invariantes `int` e `bool` são conferidas na construção, na atribuição, em `set_<campo>` e em `try_set_<campo>`. Capturas de campo como `old(account.balance)` ainda pedem a VM comum ou o backend Rust. |

```sh
astra build examples/mikasa/contracts-combined.mika -o checked.ast
astra run checked.ast
```

Se um modo otimizado do Astra recusar o programa, use `astra run` comum ou `mikasa run --backend rust` com o Cargo. Se um `.ast` não for reconhecido ou estiver com versão incompatível, gere-o de novo a partir do código-fonte com o Astra atual; não mude manualmente o cabeçalho. Se uma regra falhar, confira a função ou operação indicada, os valores de entrada e, no caso de `invariant`, o estado completo proposto.

## Mais informações

- [Sintaxe dos contratos de função](contracts.md)

- [Captura de campos mutáveis](old-field-contracts.md)

- [Sintaxe das invariantes de tipos](type-invariants.md)

- [Limites da verificação estática](mikasa-verify.md)

- [Host e runtime da MocidaUI](mui.md)
