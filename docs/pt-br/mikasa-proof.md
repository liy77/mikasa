# Conferir uma prova ou inspecionar uma obrigação

[English](../en/mikasa-proof.md)

Use `mikasa proof` para conferir um enunciado matemático escrito em um arquivo
**.mproof**. Use `mikasa verify` para examinar as operações que o verificador
consegue analisar em uma função **.mika**. São duas perguntas diferentes.

## Provar uma propriedade de uma função dependente

Em [self-equality.mproof](../../examples/proof/self-equality.mproof), o primeiro
teorema diz que todo natural é igual a si mesmo. O segundo aplica esse
teorema a um número:

```text
theorem self_eq : (Pi x Nat (Eq Nat x x)) = (lam x refl);
theorem three_eq : (Eq Nat 3 3) = (app self_eq 3);
```

`Pi` dá um nome à entrada para que o tipo do resultado possa depender dela.
`lam` constrói a função; `refl` prova a igualdade quando os dois lados são
iguais por definição. Trocar o tipo do segundo resultado por `(Eq Nat 3 4)`
faz a checagem falhar.

```sh
mikasa proof examples/proof/self-equality.mproof
mikasa proof examples/proof/open-equality.mproof --format json
```

O segundo exemplo troca `refl` por `?step` de propósito. O relatório mostra o
nome do termo que falta, o tipo esperado e o contexto local. Declarações
seguintes não podem usar um teorema incompleto. Códigos de saída: **0** se
todas as declarações passaram, **1** para prova em aberto e **2** para entrada
inválida, termo rejeitado ou erro de leitura ou limite. O tamanho máximo é
64 KiB. Há limites de profundidade e trabalho; atingir um limite não demonstra
que o enunciado seja falso.

## Inspecionar o programa, não o teorema

```sh
mikasa verify examples/mikasa/verify_damage.mika --function damage_at --format goals --show-proved
```

Leia o estado, o alvo e os fatos de cada obrigação. Uma obrigação de segurança
trata da operação analisada; um bloqueio de análise indica que o verificador
não cobre aquele trecho. Os intervalos em bytes excluem o último índice; o ID
só vale para aquela revisão do fonte. Um fato pode depender de uma pré-condição
da função. Limitar os itens exibidos não transforma um resultado em aberto em
prova.

A linguagem de provas se inspira no [AnTT do Rattle](https://github.com/anthropics/rattle/tree/main/antt).
Não implementa o AnTT completo, não oferece primitivas cúbicas e não lê os
arquivos de prova do Rattle. Uma prova isolada não resolve obrigações do
programa, não elimina verificações em execução e não certifica um backend.
Mantenha o [verificador de código](mikasa-verify.md), as checagens de cada
backend e os testes executáveis.
