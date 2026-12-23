# Mikasa vs. Rust vs. C: December 17, 2026

[Portuguese edition](pt-br/astra-benchmark-2026-12-17.md)

See the [follow-up AOT and JIT optimization round](astra-benchmark-speed-follow.md).

The Astra compiler measured here is **`39c6b65`**. Previous reference:
`f0437d2`. Linux x86-64, AMD EPYC 9V45, Rust 1.100.1, and GCC 14.2.0.
Timed processes were pinned to logical CPU 2 except for the additional
control run on CPU 6. The host is shared; close results or results with
high variability are not clear wins.

Astra compiled faster on all seven workloads. Compared with C without
extra checks, medians favored Mikasa on recurrence, addition/subtraction,
branching, and calls, favored C on signed remainder, and were nearly tied
on vector traversal. Calls improved the most between Astra revisions:
27.04% less time per pair, with all 20 pairs faster.

<a id="rust-e-c-com-checagens"></a>

## Rust and C with checks

Milliseconds, **median (p90)**, 12 samples and three warmups per case.
The three tools alternate in order. Compilation measures the time from
source to executable; execution measures the prebuilt binary's process.
The suite verifies all outputs and five expected arithmetic failures.

<a id="compilação"></a>

### Compilation

| Case | Mikasa AOT | Rust | C23 |
| --- | ---: | ---: | ---: |
| Recurrence | 1.33 (3.50) | 51.63 (57.01) | 28.18 (31.71) |
| Addition/subtraction | 1.27 (1.54) | 48.72 (74.69) | 27.32 (28.80) |
| Branch | 1.40 (1.59) | 51.94 (61.61) | 29.78 (35.82) |
| Nested calls | 1.30 (1.42) | 50.17 (51.05) | 27.43 (29.36) |
| Signed remainder | 1.32 (1.72) | 48.00 (50.93) | 29.78 (30.24) |
| Vector traversal | 1.43 (1.55) | 64.02 (65.97) | 33.58 (34.39) |
| 512 functions | 4.15 (6.26) | 73.77 (83.13) | 55.63 (58.25) |

<a id="execução"></a>

### Execution

| Case | Mikasa AOT | Rust | C23 |
| --- | ---: | ---: | ---: |
| Recurrence | 35.97 (36.69) | 39.64 (40.16) | 39.59 (40.19) |
| Addition/subtraction | 5.26 (5.38) | 9.02 (9.29) | 8.63 (8.94) |
| Branch | 74.62 (76.92) | 81.80 (84.64) | 80.60 (82.09) |
| Nested calls | 62.14 (70.19) | 86.00 (108.62) | 78.97 (82.33) |
| Signed remainder | 40.79 (41.10) | 42.53 (43.15) | 42.01 (42.51) |
| Vector traversal | 15.25 (15.67) | 15.55 (16.73) | 15.28 (15.63) |

The 512-function workload only measures compilation: Rust and C can
precompute the result. The vector workload includes allocation, shuffling,
and 4 million dependent accesses, not just the final loop.

<a id="antes-e-depois-no-astra"></a>

## Astra before and after

Twenty alternating pairs on the same CPU, after four warmups. Paired
improvement is the median time reduction across individual pairs (positive
is better). The two columns' absolute medians are calculated separately.

| Execution | Before (ms) | After (ms) | Time saved per pair | Faster pairs |
| --- | ---: | ---: | ---: | ---: |
| Recurrence | 35.42 | 35.40 | -0.05% | 9/20 |
| Addition/subtraction | 5.51 | 5.44 | 1.81% | 12/20 |
| Branch | 79.47 | 75.21 | 6.74% | 16/20 |
| Nested calls | 83.92 | 61.12 | 27.04% | 20/20 |
| Signed remainder | 41.22 | 41.46 | -0.23% | 9/20 |
| Vector traversal | 15.66 | 15.54 | 0.68% | 13/20 |

The x86-64 backend now optimizes some remainder tests for powers of two
without losing the sign. It uses a split product for remainder in certain
helpers, falling back to signed division outside the proven range. It
inlines vector reads in loops with the same null and bounds checks.
Compiler tests cover extreme values, single evaluation, and index
failures. No Mikasa checks were disabled.

<a id="comparação-direta-com-c-comum"></a>

## Direct comparison with plain C

Here C uses `-std=c23 -O3`, ordinary operators, and direct indexing only
in the vector workload inherited from the suite. This version runs only
on fixed inputs with known mathematical bounds. The permutation contains
only valid indices, and the cursor starts at zero and never leaves it.
The generator produces a remainder in `[0, i)` before each swap, the
product fits in i64, and the traversal total is at most
`4_000_001 * 65_535`. The plain C fixture also passed ASan (with leak
detection disabled) and UBSan outside timing.

The two versions alternate on the same cases (CPU 2, 12 samples,
milliseconds, median and p90). The raw data includes an independent
repeat on CPU 6.

| Case | Mikasa AOT with checks | Plain C |
| --- | ---: | ---: |
| Recurrence | 36.66 (44.95) | 39.64 (40.64) |
| Addition/subtraction | 5.35 (5.45) | 8.60 (9.09) |
| Branch | 72.23 (75.44) | 79.86 (82.83) |
| Nested calls | 63.40 (82.58) | 84.99 (115.23) |
| Signed remainder | 45.44 (60.25) | 41.36 (47.13) |
| Vector traversal | 15.75 (17.51) | 15.81 (18.07) |

<a id="jit-e-aot-recorrência"></a>

## JIT and AOT (recurrence)

A separate round on CPU 2, with 11 samples per scenario. Medians in ms.
JIT compiles once per process; AOT launches a fresh process for each
repetition and uses a prebuilt binary. This is not a JIT comparison with
Rust or C and does not establish how other programs will perform.

| Repetitions | JIT process | JIT preparation | Execution JIT | AOT processes |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 51.02 | 1.62 | 47.31 | 36.28 |
| 8 | 403.40 | 1.87 | 392.19 | 293.86 |

<a id="reprodução"></a>

## Reproduce

```sh
cargo build --locked --release -p astra-vm --bin astra
taskset -c 2 bash scripts/bench_astra_rust_c.sh target/release/astra
taskset -c 2 bash scripts/bench_astra_revisions.sh ASTRA_ANTERIOR target/release/astra
taskset -c 2 bash scripts/bench_astra_rust_c.sh --compare-bounded target/release/astra
cargo build --locked --release -p astra-vm --features jit --bin astra
taskset -c 2 bash scripts/bench_astra_jit.sh target/release/astra
```

For this revision, 730 workspace tests passed (one ignored), and strict
Clippy passed. The benchmark does not cover Windows, macOS, WebAssembly,
networking, concurrency, or full applications. The suite emits a Windows
executable but does not measure it on Linux.

Raw data: [three compilers](benchmarks/native-39c6b65-three-way.txt),
[paired revisions](benchmarks/native-39c6b65-paired.txt),
[C without extra checks](benchmarks/native-39c6b65-bounded.txt),
[C repeat on CPU 6](benchmarks/native-39c6b65-bounded-cpu6.txt), and
[JIT/AOT](benchmarks/native-39c6b65-jit.txt).
