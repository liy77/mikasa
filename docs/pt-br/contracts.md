# Contratos de função

[English](../en/contracts.md)

Use `requires` antes do corpo, `ensures` após retornos normais e `ghost` para valores locais ao contrato. As cláusulas rodam em execução e são diferentes do verificador opcional `mikasa verify`. `vetor.len()` é a única chamada permitida: num parâmetro é o tamanho na entrada, em `result` o tamanho devolvido. O AOT nativo também executa contratos inteiros, booleanos e de tamanho.

[Guia completo, exemplos e limitações por backend](checked-programs.md).

```mika
func int credit(balance: int, amount: int)
    requires { balance >= 0 && amount >= 0 }
    ghost { before = balance }
    ensures { result >= before && result - old(balance) == amount }
{
    if amount == 0 { return balance }
    return balance + amount
}

func main() {
    println("${credit(7, 5)}")
}
```

```sh
mikasa run --backend rust examples/mikasa/contracts.mika
astra run examples/mikasa/contracts.mika
```
