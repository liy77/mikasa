# Native executable size and the bootstrap compiler

[Português (Brasil)](../pt-br/native-size.md)

An Astra AOT program is not a copy of the Astra SDK executable. The supported
subset produces a Linux ELF or Windows PE without embedding the compiler, a VM,
or a Rust runtime. Local x86-64 jumps use the shorter encoding when the assembler
can prove the displacement fits. This does not change the program's checks.

To enforce **less than 1,000,000 bytes** for a particular build, set a ceiling
of 999,999 bytes:

```sh
astra build --native main.mika --target linux-x86_64 --max-bytes 999999 -o main.elf
astra native main.mika --target windows-x86_64 --max-bytes 999999 -o main.exe
mikasa vm build --native main.mika --target linux-x86_64 --max-bytes 999999 -o main-vm.elf
```

The flag is an inclusive byte limit. It checks the **final** image and fails
before creating or changing the output if the image is too large. It is not
compression and does not promise that an arbitrary program fits. Code,
literals, runtime features and container alignment affect the result. It
measures the file, not mapped memory. Independently compile and validate each
target you intend to ship.

For Linux ELF programs with writable runtime state, the zero-filled segment
occupies virtual memory but contributes no file bytes. The file ends after the
executable segment instead of padding to the next memory page.

Run the script from a checkout with a current Astra binary to reproduce the
size ceiling on three representative programs in both formats:

```sh
scripts/benchmarks/native/check-size.sh "$(command -v astra)"
```

## Initial size comparison

On Linux x86-64, two equivalent checked-arithmetic suite programs produced
the following executable file sizes in bytes:

| Program | Mikasa | Blood 0.0.22 | C | Rust |
| --- | ---: | ---: | ---: | ---: |
| branch | 935 | 204,168 | 16,128 | 4,486,784 |
| signed | 838 | 204,168 | 16,128 | 4,487,032 |

The executables were checked against their expected output, with no separate
stripping or compression step. File sizes exclude external dependencies;
compiler options, hashes and samples are in the [measurement receipt](../benchmarks/native-size-pilot-2026-12-25.json).
These two programs do not guarantee a size ordering for every binary. This
two-sample pilot measures size and does not confirm runtime performance.

[The first Mikasa-written stage](../../bootstrap/README.md) creates tiny
Linux executables for a limited arithmetic subset. The existing Astra builds
this stage; the stage cannot compile itself or replace the current toolchain.
The shipped SDK is still built from Rust by Cargo.
