# Mikasa: verificação estática experimental

[English](../en/mikasa-verify.md) · [Full guide / Guia completo](checked-programs.md)

Para checar operações inteiras em uma função pouco complexa sem executar o
programa:

```sh
mikasa verify examples/mikasa/verify_damage.mika --function damage_at
```

O verificador usa a árvore sintática do Mikasa. Ele tenta demonstrar que
divisores não podem ser zero, que índices de arrays literais de tamanho conhecido
ficam entre zero e o tamanho menos um, e que a aritmética inteira não estoura
no modelo conservador descrito abaixo. Por exemplo, a mesma precondição que
protege a indexação em tempo de execução pode limitar o intervalo verificado:

```mika
func int damage_at(index: int, divisor: int)
    requires { index >= 0 && index < 3 && divisor > 0 }
{
    damage = [12, 24, 36]
    return damage[index as usize] / divisor
}
```

A ferramenta checa **só as operações selecionadas**, não a correção do programa,
a validade dos chamadores nem as cláusulas `ensures`. As condições simples de
`requires` são assumidas na entrada da função; contratos e verificações do
runtime continuam ativos. Funções chamadas, módulos importados, lógica de UI,
campos, laços, ramificações, efeitos e mutações não são verificados. O comando
não gera código, baixa dependências nem altera o projeto.

O subconjunto aceita funções livres não genéricas, parâmetros `int` / `i64`,
bindings imutáveis e retornos diretos. Para inferir resultados de soma,
subtração, multiplicação e negação, usa o intervalo seguro do inteiro assinado
de 32 bits mesmo quando a operação real pode ter largura maior. Uma faixa que
não cabe fica aberta, sem aproveitar um possível valor truncado. A divisão e
o resto consideram também o caso de overflow `MIN / -1`.

- **0**: houve pelo menos uma obrigação, todas as verificações desse recorte
  passaram e não houve achados em aberto.
- **1**: há condição não demonstrada, código fora do subconjunto ou não foi
  encontrada nenhuma obrigação.
- **2**: erro de uso, leitura, seleção da função, sintaxe ou limite de entrada.

Sem `--function`, o alvo são as funções livres do arquivo selecionado. Sem
arquivo, usa a entrada de `mikasa.toml` ou `main.mika`. A primeira versão aceita
um arquivo de até 256 KiB, 2.048 tokens relevantes e 96 níveis de delimitadores.
O diagnóstico informa o arquivo, linha, coluna e função quando localiza uma
condição em aberto.

Inspirado na ideia de obrigações explícitas do [guia do Rattle](https://github.com/anthropics/rattle/blob/main/rattle/docs/GUIDE.md#operators-need-proofs);
não integra o AnTT nem substitui a verificação de tipos, a compilação ou os testes.
