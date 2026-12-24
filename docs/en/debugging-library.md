# Debug diagnostics / Diagnosticos de depuracao

[Português (Brasil)](../pt-br/debugging-library.md)
`dbg` is a built-in value-producing debug operation, inspired by Rust's `dbg!`.
It does not need an import and accepts both `dbg(...)` and `dbg!(...)`.
It evaluates each operand exactly once, prints diagnostics to stderr, and yields
the value itself; multiple operands yield a tuple in operand order, and an
empty call emits a location marker and returns unit.

```mikasa
#[needs(io)]
func main() {
    value = dbg(20 + 22)
    println(value)
    dbg("value=$value")
    dbg!(value, true)
}
```

The Rust transpiling backend uses Rust's standard macro, including its Debug
trait checks, generated Rust file/line and expression labels. Astra VM (source
and bytecode) uses its own cycle-safe value view, including source line and
runtime type; strings are quoted. Capture-mode VM output retains diagnostic
messages alongside captured program output. AOT and JIT currently reject dbg
explicitly, rather than discard output or silently lower it to an ordinary
print. The capability checker requires `io` whenever a checked function calls
dbg; it never treats debug output as pure. Debugging may expose ordinary values
in logs, so avoid printing secrets.

## Portugues

`dbg` e um recurso nativo de diagnostico que nao exige importacao. As formas
`dbg(valor)` e `dbg!(valor)` avaliam o valor uma unica vez, escrevem o diagnostico
em stderr e devolvem o mesmo valor. Multiplos argumentos retornam uma tupla;
uma chamada vazia retorna unit. O backend Rust usa a macro padrao do Rust;
a VM Astra mostra linha, tipo e valor, preservando as strings e protegendo
a formatacao recursiva contra ciclos. AOT e JIT nao sao suportados nessa etapa
e rejeitam o uso explicitamente. Em funcoes com capacidades declaradas,
`#[needs(io)]` e obrigatorio.
