# Diagnósticos de depuração

[English](../en/debugging-library.md)

dbg é uma operação nativa inspirada em dbg! de Rust, não exige importação.
dbg(valor) e dbg!(valor) avaliam cada argumento uma única vez, escrevem o
diagnóstico em stderr e devolvem o próprio valor. Múltiplos argumentos
retornam uma tupla; uma chamada vazia retorna unit.

```mikasa
#[needs(io)]
func main() {
    value = dbg(20 + 22)
    println(value)
    dbg("value=$value")
    dbg!(value, true)
}
```

O backend Rust utiliza sua macro padrão e verifica o trait Debug. A VM Astra
mostra linha, tipo e valor, com strings entre aspas e formatação que protege
contra ciclos. A saída capturada também contém os diagnósticos. O recurso
funciona em fonte e bytecode comum da VM; AOT e JIT rejeitam explicitamente
em vez de apagar o diagnóstico. Funções com capacidades declaradas precisam
de io. Evite expor segredos em logs.
