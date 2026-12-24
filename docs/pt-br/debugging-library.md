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
mostra tipo e valor, com strings entre aspas e formatação que protege
contra ciclos. A linha aparece apenas quando há correspondência inequívoca com
os tokens da origem; bytecode sem fonte ou imports e interpolações ambíguos
omitem o número da linha. A saída capturada também contém os diagnósticos. O recurso
funciona em fonte e bytecode comum da VM. O AOT direto escreve em stderr no
executável PE/ELF, aceitando zero ou um argumento escalar int, bool, string
f32, f64 ou unit, ou um registro escalar com derive Debug, cujos campos sao exibidos e o valor devolvido por copia. O JIT usa a mesma preparacao verificada, incluindo seu float. Texto nativo
é emitido em UTF-8 bruto; vários argumentos, vetores e handles opacos são
rejeitados nos backends compilados. Funções com capacidades declaradas precisam
de io. Evite expor segredos em logs.
