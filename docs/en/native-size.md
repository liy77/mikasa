# Native executable size and the bootstrap compiler

[Português (Brasil)](../pt-br/native-size.md)

An Mikasa Native program is not a copy of the Astra SDK executable. The supported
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

## Current matched size and timing comparison

On Linux x86-64 (AMD EPYC 9V74, overlayfs, CPU affinity 2), the current
Mikasa revision `3681fc9` and the three rival compilers generated and ran
the same checked-arithmetic fixtures. Each displayed size comes from the
actual binaries used for the 12 measured compilations and runs, after four
warmups. The 512-function fixture verifies its output but measures only
compile time. Sizes were constant across measured samples in this run.

| Program | Mikasa | Blood 0.0.22 | C23 | Rust |
| --- | ---: | ---: | ---: | ---: |
| Recurrence | 723 B | 119.41 KiB | 15.77 KiB | 4.39 MiB |
| Add / subtract | 695 B | 119.35 KiB | 15.76 KiB | 4.39 MiB |
| Branching | 935 B | 119.35 KiB | 15.76 KiB | 4.39 MiB |
| Function calls | 817 B | 119.41 KiB | 15.76 KiB | 4.39 MiB |
| Signed remainder | 838 B | 119.35 KiB | 15.76 KiB | 4.39 MiB |
| Vector traversal | 1.78 KiB | 129.98 KiB | 15.90 KiB | 4.39 MiB |
| 512 functions (compile only) | 27.83 KiB | 171.23 KiB | 15.58 KiB | 4.39 MiB |

Mikasa produced smaller files than Blood in all seven workloads and the
smallest files among all four in six; C generated a smaller file for the
512-function fixture. There is no separate strip or compression step.
File sizes exclude external libraries. The matching time measurements
had the lowest Mikasa median for all seven compilations and all six timed
runs. This is not a guarantee for all programs or tail latencies.

Each executable's SHA-256 was checked again before execution; stdout,
exit status and empty stderr were verified for every warmup and measured
run. See the [complete matched timing and size receipt](../benchmarks/native-four-sized-3681fc9-2026-12-25.json),
[benchmark dashboard](https://liy77.github.io/mikasa/docs/benchmarks/#checked),
and [reproduction harness](../../scripts/benchmarks/native/README-four.md).
The earlier [two-case size pilot](../benchmarks/native-size-pilot-2026-12-25.json)
and [WSL2 timing receipt](../benchmarks/native-four-2858a6b.json) are preserved
as separate historical evidence, not mixed into this measurement.

[The first Mikasa-written stage](../../bootstrap/README.md) creates tiny
Linux executables for a limited arithmetic subset. The existing Astra builds
this stage; the stage cannot compile itself or replace the current toolchain.
The shipped SDK is still built from Rust by Cargo.
