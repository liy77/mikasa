# Self-hosted native bootstrap

`runtimecc.mika` is a small, **self-hosting Mikasa compiler for Linux x86-64**.
Astra seeds the first compiler; the result compiles the same Mikasa source
into a new compiler, and that compiler independently produces byte-identical
output. It does not invoke Astra, Rust, Cargo, an assembler, a linker, or a VM
after the seed build. It emits Linux ELF directly.

```sh
astra build --native bootstrap/runtimecc.mika --max-bytes 999999 -o runtimecc
sh bootstrap/check-self-host.sh ./runtimecc bootstrap/runtimecc.mika

# Build another generation using only the compiler just built.
./runtimecc < bootstrap/runtimecc.mika > runtimecc-next
chmod +x runtimecc-next

cat <<'SRC' | ./runtimecc-next > score
func int score(n: int) {
    mut i = 0
    mut sum = 0
    while i < n { i += 1; sum += i }
    if sum >= 10 { return sum - 1 } else { return sum }
}
func main() { native_exit(score(native_argc())) }
SRC
chmod +x score
./score a b c d
echo "$?" # 9
```

Measured on Linux x86-64: Astra's seed was **28,672 bytes**; both self-built
stages were **39,454 bytes** with identical contents; the loop/branch example
was **802 bytes**. Executables are static position-independent ELF64 with RX
code, a separate zero-filled RW byte bank, and a non-executable stack. The
1 MiB bank is runtime address space, not file contents.

## Supported subset

- A single source file (at most 65,536 bytes), with `main` last. Up to 96 named
  helpers returning `int`, `bool`, or no value; up to eight typed parameters
  and 32 active local slots per frame. Forward and recursive calls are patched
  to real relative offsets. Recursion is guarded at 255 active helper frames.
- Checked signed i64 arithmetic, precedence, comparisons and short-circuit
  boolean expressions. Scoped variables and checked integer updates;
  `if`, `else if`, `while`, `loop`, half-open `for`, and nearest-loop
  `break`. Arithmetic overflow, division by zero and runtime bounds faults
  exit with code 2 instead of relying on processor faults.
- The supported stream intrinsics use stdin, stdout, a checked byte bank,
  argument count and process exit. `eprintln` takes a single plain ASCII
  literal; no escape sequences. A compact, exact `#[needs(io, fs, process)]`
  spelling is accepted for the bootstrap; this is not a general effects checker.
- LLVM, Rust, and Python are not required to run these ELF files. This subset
  does **not** provide modules, heap ownership, the full standard library,
  the Mikasa SDK/VM/JIT/transpiler, or another target OS/architecture.

Run the full gate and the differential suite on the self-produced compiler:

```sh
ASTRA="$(command -v astra)" sh bootstrap/test-self-host-gate.sh
```
