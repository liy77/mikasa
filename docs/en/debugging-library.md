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
messages alongside captured program output. Source lines are emitted only
when the legacy parser span can be matched unambiguously to the original
source tokens. Bytecode without source and programs with ambiguous imported
or interpolated source locations omit the line marker rather than invent one.

Direct native AOT supports zero operands (unit) or one int, bool, string,
f32, f64 or unit operand, and one checked record deriving Debug; it emits real stderr writes inside the standalone PE/ELF,
without an interpreter or external toolchain. The checked JIT path uses the
same checked single-operand model (and its existing float type). A record deriving Debug renders its named fields and returns a value copy. Native/JIT
print text as its actual UTF-8 bytes, not quoted/escaped Debug notation.
Interpolated text must already be representable as a first-class value in
the selected compiled backend; dbg will not silently discard its result.
Multiple operands and opaque/vector handles are rejected by compiled
backends, as their one-word ABI does not support returning tuples or safely
rendering these handles.

The capability checker requires `io` whenever a checked function calls
dbg; it never treats debug output as pure. Debugging may expose ordinary values
in logs, so avoid printing secrets.

## Portugues

`dbg` e um recurso nativo de diagnostico que nao exige importacao. As formas
`dbg(valor)` e `dbg!(valor)` avaliam o valor uma unica vez, escrevem o diagnostico
em stderr e devolvem o mesmo valor. Multiplos argumentos retornam uma tupla;
uma chamada vazia retorna unit. O backend Rust usa a macro padrao do Rust;
a VM Astra mostra linha, tipo e valor, preservando as strings e protegendo
a formatacao recursiva contra ciclos. A linha aparece apenas quando se pode
confirmar a correspondencia com os tokens da fonte; o bytecode sem fonte e
origens ambiguas nao recebem uma linha inventada. O AOT nativo emite a saida diretamente
no PE/ELF; aceita zero ou um argumento escalar (int, bool, string, unit) ou um registro escalar derivando Debug.
O JIT utiliza o mesmo modelo escalar e aceita tambem o float que ja suporta.
Strings sao emitidas como bytes UTF-8, sem escapar; multiplos argumentos e
handles de colecoes sao rejeitados nos backends compilados. Em funcoes com capacidades declaradas,
`#[needs(io)]` e obrigatorio.
