# Call Mikasa functions from C or C++

[Português (Brasil)](../pt-br/mikasa-c-interop.md)

`mikasa c-lib` packages functions from a Mikasa source file as a static
library for the current machine. This lets you migrate one module at a time
without rewriting the program that already calls those functions.

```sh
mikasa c-lib examples/mikasa/c-lib/counter.mika --export triangular,even

cc -std=c11 -I dist/c/counter examples/mikasa/c-lib/client.c \
  dist/c/counter/libcounter.a $(cat dist/c/counter/counter.link.txt) \
  -o dist/c/counter/client

./dist/c/counter/client
# 8 -> 36 (even)
```

The artifacts are `counter.h`, `libcounter.a` (or `counter.lib` with MSVC),
and `counter.link.txt`. The last file lists the system libraries requested by
`rustc`, in linker order. The header already declares `extern "C"` for C++.
On Windows, use a linker from the same toolchain and architecture as `rustc`.

Symbols use the format `mika_<biblioteca>_<funcao>` (library and function).
By default, the library name comes from the file; use `--name` to specify a
different name. Avoid reusing prefixes for libraries that will be linked
together. Choose the output directory with `-o DIR`. Otherwise, the command
uses `build.output_dir` from `mikasa.toml` (or `dist`) with the suffix
`c/<biblioteca>`. Without `FILE`, it uses the configured entry point or
`main.mika`.

## Interface limits

- Export top-level functions with explicit parameter types and a
  [`#[needs(...)]` contract](./blood-inspiracao.md). The compiler also checks
  the code they call; imports and opaque calls do not get implicit permission.
- Parameters and results support signed and unsigned 8-, 16-, 32-, and 64-bit
  integers, `f32`, `f64`, and `bool`. Mikasa aliases such as `int` (`int64_t`)
  and `float` (`double`) work too. A function with no result becomes `void`.
  At the boundary, `bool` is `uint8_t`: a nonzero input represents true;
  output is 0 or 1.
- Strings, pointers, references, collections, generics, and types with
  variable layout are not accepted by the ABI. The library is built from a
  single file of Mikasa functions with no imports. This command does not
  support calls from Mikasa to C; use the separate [@c library](native-c-ffi.md).
- Function code is transpiled to Rust and compiled with `rustc`, **without
  Cargo or rustfmt**. The implementation uses `forbid(unsafe_code)`. The only
  generated exception is the attribute that sets the name of each C symbol.
  Integer overflow checks stay enabled. A panic terminates the process
  instead of crossing the C boundary. This is not an error-recovery mechanism
  or a sandbox for untrusted code.

The command targets the current machine and does not use Astra's AOT backend.
