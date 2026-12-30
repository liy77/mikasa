# Declarative macros

[Português (Brasil)](../pt-br/macros.md)

Macros are code templates written in Mikasa. The compiler expands them before type/effect analysis and code generation. The same declaration works in the Rust transpiler and Astra VM, ownership-checked VM, JIT and native AOT, within each backend's supported language subset. There is no external macro interpreter, arbitrary compile-time code execution, or dependency on Rust's `macro_rules!`.

## First macro

Declare a macro outside functions. Its name is followed by typed parameters and a braced template. Invoke it with `name!(...)` and insert an argument using `$parameter`.

```mika
macro square(x: expr) { $x * $x }

func main() {
    println(square!(2 + 3))
}
```

Result: `25`. An `expr` argument is inserted in parentheses to preserve precedence. Expansion duplicates the expression; side effects occur each time it is used. To evaluate an expression only once, bind it to a hygienic local as in the next example.

## Parameters and calls

| Kind | Accepts |
| --- | --- |
| `expr` | One valid Mikasa expression, spliced in parentheses. |
| `ident` | One identifier, not an operator or qualified path. |
| `block` | A braced block with its contents preserved. |
| `tokens` | A nonempty balanced token fragment, checked semantically after expansion. |

Use `parameter: kind...` only on the last parameter to accept zero or more comma-separated arguments. The delimiters `()`, `[]`, `{}` may nest. A trailing comma is accepted. Generic angle brackets are not special argument delimiters; if a fragment contains ungrouped type commas, put it inside an appropriate delimiter where the language grammar permits.

## Explicit hygiene and single evaluation

`$$name` creates a fresh deterministic identifier, distinct from other identifiers in the file. Every occurrence of `$$name` within one invocation refers to the same variable. Separate invocations do not share it. Use `$$` for macro temporaries; a plain name remains literal and can intentionally refer to the caller's context. An `ident` parameter can deliberately modify a caller variable.

```mika
macro double_once(target: ident, value: expr) {
    mut $$temporary = $value
    $target = $$temporary + $$temporary
}

func main() {
    mut total = 3
    mut temporary = 99
    double_once!(total, total + 1)
    println(total)
    println(temporary)
}
```

Result: `8` and `99`. The template identifier does not capture the caller's `temporary` variable. The expression `total + 1` is evaluated once.

## Variadics, repetition and multiple rules

Within a template, `repeat(values) { ... }` expands its contents once per variadic argument. `$values` within the repetition represents the current element. Outside repetition, `$values` forwards all elements separated by commas. A fresh name bound before the repetition is shared; fresh names first introduced within an iteration are distinct. Nested repetitions are rejected.

```mika
macro accumulate(target: ident, values: expr...) {
    repeat(values) { $target += $values }
}

macro choose(a: expr) { $a }
macro choose(a: expr, b: expr) { $a + $b }

func main() {
    mut total = 0
    accumulate!(total, 1, choose!(2, 3), 4)
    accumulate!(total)
    println(total)
}
```

Result: `10`. Several declarations may share a name when their parameter patterns differ. Resolution prefers fixed arity over variadic, then more constrained kinds (`ident`/`block`, then `expr`, then `tokens`). Ties or no matching rule are errors, and duplicate rules are rejected. Inner macro calls expand before matching the outer invocation.

```mika
func int sum3(a: int, b: int, c: int) { return a + b + c }
macro forward(values: tokens...) { sum3($values) }

func main() {
    println(forward!(1, 2, 3))
}
```

Variadic forwarding above corresponds to `sum3(1, 2, 3)` and prints `6`; the backend checks the emitted function signature.

## Generate functions and blocks

```mika
macro define(name: ident, body: block) {
    func int $name() $body
}

macro when(condition: expr, body: block) {
    if $condition $body
}

define!(answer, { return comptime(3 * 7) })

func main() {
    when!(answer() == 21, { println("ok") })
}
```

Result: `ok`. `define!` emits a file-scope function. `when!` emits normal control flow. `comptime` is evaluated after macro expansion. Valid declaration attributes, including capability annotations, may be emitted, but macros do not bypass backend checks. Secrets, I/O, networking and unsafe operations remain subject to ordinary rules.

## Backend configuration

```mika
#[config(backend = "native")]
macro backend_value() { 1 }

#[config(not(backend = "native"))]
macro backend_value() { 2 }

func main() {
    println(backend_value!())
}
```

The compiler first selects `#[config]` declarations; macros disabled by the target are not expanded. It then expands macros, selects emitted configuration attributes and evaluates `comptime`. The example returns 1 in native AOT and 2 in other backends.

## Built-in `cat!`

`cat!` joins any number of text expressions. It is available in every file and does not need a declaration. A file that defines its own `macro cat` keeps that definition.

```mika
func main() {
    println(cat!("Nexus", " ", "LLM"))
}
```

Result: `Nexus LLM`. Zero arguments produce an empty string. Each argument is evaluated once, in order. The expansion uses native string `+`, so the same call works in native AOT, the VM and the Rust backend.

## Diagnostics and limits

```mika
macro require_name(name: ident) { $name }

func main() {
    require_name!(1 + 2)
}
```

The invocation above is invalid: an `ident` cannot match an expression. Macro errors point to the original invocation byte range (UTF-8). Invalid definitions or unknown parameters also point to the original source. The `macros::Expansion::original_span` API maps expanded-text diagnostics back to their origin. Later `comptime` or type diagnostics may refer to expanded text; the AST keeps that text for checking.

Per-file bounds: 128 rules; 32 parameters; 256 arguments per invocation; 64 KiB per argument/template; 128 nested delimiters; 32 recursive expansion levels; 1,024 invocations; 8 MiB expanded source and 32 MiB expansion work. Recursion stops at the bound without running external code.

Definitions are file-local and may be used before declaration. No cross-file macro exports/imports, procedural macros, semantic introspection, token pasting, macro-generating macros, nested repetition or parameter interpolation inside literals/attributes. Comments, literals, attributes and existing macros without a declared rule are left intact by expansion. Literal identifiers in templates are not automatically hygienic: use `$$` for internal names. A macro may emit code unsupported by a backend; in that case the compiler rejects that code.

## Complete example and execution

The file [declarative_macros.mika](../../examples/native/declarative_macros.mika) combines these techniques and prints five `true` checks.

```sh
astra run examples/native/declarative_macros.mika
astra run --owned examples/native/declarative_macros.mika
astra jit examples/native/declarative_macros.mika
astra build --native examples/native/declarative_macros.mika -o macros.exe
mikasa build --backend rust examples/native/declarative_macros.mika
```

Run the produced native binary (use a filename without `.exe` on Linux). JIT requires the `jit` feature. The Rust transpiler produces a Cargo project; build/run the generated Rust normally. No backend substitution occurs on expansion or compilation failure.


See also [compile-time metaprogramming](metaprogramming.md) for named constants, assertions and static record metadata.
