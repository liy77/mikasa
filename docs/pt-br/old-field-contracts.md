# Captura de campos mutáveis

[English](../en/old-field-contracts.md)

Compare a cópia do valor de entrada com o valor após o retorno normal. Use um campo escalar direto de uma struct comum, não genérica, declarada no mesmo arquivo e recebida por um parâmetro mutável tipado.

[Guia completo, exemplos e limitações por backend](checked-programs.md).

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
```

```sh
mikasa run --backend rust examples/mikasa/contracts-old-field.mika
astra run examples/mikasa/contracts-old-field.mika
```
