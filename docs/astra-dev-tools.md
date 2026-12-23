# Editing, testing, and build-time evaluation in Astra

[Portuguese edition](pt-br/astra-dev-tools.md)

<a id="checagem-contínua"></a>

## Continuous checking

```sh
astra watch examples/mikasa/capabilities/main.mika
astra watch examples/mikasa/capabilities/main.mika --once --target linux-x86_64
```

`watch` checks the native subset. It keeps the session in memory and reuses results for unchanged functions when relevant inputs stay the same. Signature or import-resolution changes can invalidate more functions. It writes no executable or cross-process cache. The backend may still revalidate or regenerate code internally; this is not incremental linking. Use --once for a single check with a success/error exit status and --interval-ms to adjust the polling interval.

<a id="builds-reproduzíveis-em-ci"></a>

## Reproducible CI builds

To verify source integrity and reproduce AOT executables in CI, use [astra lock and astra native --locked](astra-native-lock.md).

<a id="arquivos-e-relógio-de-teste"></a>

## Test files and clock

```sh
astra test examples/mikasa/dev-tools/services.mika --time-ms 1700000000000 --file input.txt=examples/mikasa/dev-tools/input.txt
```

Each VM test run gets virtual files and a clock. --file explicitly reads the named local fixture and copies it to the virtual path. Missing virtual files do not fall back to real disk, and changes are discarded afterward. sleep_ms advances virtual time without pausing the host. This mode neither loads Rust/Cargo/Wasm nor delegates to MocidaUI. It is not a general sandbox: do not use astra test to isolate untrusted programs.

<a id="expressões-computadas-no-build"></a>

## Build-time expressions

```mika
func int answer() {
    return comptime(6 * 7)
}
```

The compiler evaluates bounded, pure scalar expressions after selecting #[config] and before checking #[needs]. The VM, native emitter, and Rust transpiler share this evaluator. It does not execute user functions, read files, or invoke Cargo. Invalid or over-limit operations fail at build time rather than runtime. This initial implementation is neither full metaprogramming nor a general compiler-time interpreter.

The subset includes i64, booleans, simple UTF-8 strings, checked arithmetic, comparisons, and conditionals. Each expression is limited to 4 KiB, 128 tokens, and 32 nesting levels. Substitution preserves line breaks and, when the value fits the available space, subsequent source byte offsets.

<a id="testar-uma-propriedade-inteira-no-executável-nativo"></a>

## Check a bounded integer property in native code

Write a standalone file with a predicate such as `func bool property(n: int)`.
Astra builds one executable for the host and runs the predicate on every integer
in the selected interval; no VM, linker or external test runner is used.

```sh
astra property examples/mikasa/property/bounded.mika --radius 512
# Check a single input, or select a different predicate with --function NAME:
astra property examples/mikasa/property/bounded.mika --case -3
```

Cases run in the order 0, −1, +1, −2, +2, …, so the first false result
is a smallest-magnitude counterexample; ties choose the negative value.
The default radius is 128, maximum 65535. A passing result covers **only**
this finite interval, not all integers or possible program states. Replay
uses the same compiler and file; `--case` and `--radius` are alternatives.

Only trusted, standalone scalar functions on Linux/Windows x86-64 are supported.
The input has no `main`, imports, or top-level statements. The checked predicate
may call local helpers but must satisfy `#[needs()]`. Exit 0 means all cases
passed; 1 means the predicate returned false; 2 means no verdict (including a
compile error, native trap or timeout). The default child timeout is 5000 ms;
use `--timeout-ms` (1–60000) to adjust it. This is not a sandbox.

[Blood's property testing](https://blood-lang.org/) searches for
reproducible counterexamples. This Astra command instead exhausts a bounded
integer interval; it does not implement random generators or general shrinking.

For an invariant relating two signed integers, give the predicate two
`int` parameters. For example, `func bool property(x: int, y: int) {
return x + y == y + x }` with `--radius 2` checks all 25 ordered pairs in
`[-2,2] × [-2,2]`. It visits the origin, then successive square borders,
so the first failure minimizes `max(abs(x), abs(y))` among the tested
pairs. Replay a failing pair with `--case=-2,1`; the first coordinate
is the first parameter. Two-input enumeration caps the radius at 180
(130,321 pairs); replay permits either coordinate up to ±65,535.
