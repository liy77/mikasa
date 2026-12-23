# Testes nomeados

[English](../en/named-tests.md)

Os testes do Mikasa seguem o mesmo formato do Blood: um nome entre aspas, um corpo e `assert`. O executor faz parte das ferramentas da linguagem. Uma verificação falsa interrompe aquele teste e o comando termina com erro.

```mika
func int add(a: int, b: int) {
    return a + b
}

test "adds two integers" {
    assert add(2, 3) == 5
}
```

```sh
astra test examples/mikasa/named_tests.mika
mikasa test examples/mikasa/named_tests.mika
astra test examples/mikasa/named_tests.mika --list
astra test examples/mikasa/named_tests.mika adds
```

`--list` mostra os nomes e não executa os corpos. Um filtro mantém os testes cujo nome contém aquele texto. `astra run` ignora os blocos `test` e executa `main`.

## Asserções

`assert condition` falha quando a condição é falsa. A mensagem vem depois da vírgula:

```mika
test "the balance stays positive" {
    assert 40 > 0, "balance should stay positive"
}
```

Uma asserção falsa imprime `FAILED` e a mensagem. Os outros testes continuam.

## Testes de propriedade

Um teste pode receber uma semente inteira, como os testes de propriedade do Blood. O executor tenta várias sementes e, se falhar, mostra a semente.

```mika
test "a seed stays positive" (seed: int) {
    assert seed >= 1
}
```

O padrão é `--cases 16`. É um conjunto fixo de sementes inteiras. O executor não reduz a entrada que falhou a um caso menor.

## Arquivos virtuais

`astra test` continua executando um programa com arquivos em memória e relógio fixo quando o arquivo não tem bloco `test`. Veja as [ferramentas de desenvolvimento](https://liy77.github.io/mikasa/docs/pt-br/tooling/).

[Exemplo executável](../../examples/mikasa/named_tests.mika).
