# Astra: signed remainder and JIT optimizations

[Portuguese edition](pt-br/astra-benchmark-speed-follow.md)

Previous reference: `57a386a` (code measured then: `39c6b65`).
AOT revision measured: `798b673`. JIT revision measured: `c79896d`.
Linux x86-64, AMD EPYC 9V45, Rust 1.100.1, GCC 14.2.0. Paired runs
and comparisons alternated executables on logical CPU 2. The host is
shared; do not treat small differences as wins.

AOT had the lowest compilation median on all seven workloads. Compared
with plain C, five execution workloads had clearly different medians,
while vector traversal was effectively tied. Compared with the previous
version, the biggest improvements were signed remainder on AOT and
recurrence on JIT, with all 20 pairs faster in both cases.

<a id="aot-desempenho-antes-e-depois"></a>

## AOT: before and after

Medians in ms, 20 pairs after four warmups. The reduction is calculated
for each pair, not by dividing the two displayed medians.

| Workload | Before (ms) | After (ms) | Time saved per pair | Faster pairs |
| --- | ---: | ---: | ---: | ---: |
| Recurrence | 36.39 | 36.59 | -0.55% | 7/20 |
| Addition/subtraction | 5.61 | 5.64 | 0.92% | 12/20 |
| Branch | 73.84 | 66.28 | 10.44% | 19/20 |
| Calls | 61.29 | 60.91 | 0.61% | 14/20 |
| Signed remainder | 44.17 | 34.90 | 19.86% | 20/20 |
| Vector | 15.95 | 16.03 | -0.32% | 10/20 |

For remainder by a constant in a loop, the fast path checks whether the
dividend fits in signed i32, uses the exact split product, and preserves
the remainder's sign. It uses the previous implementation for the
wider domain. Powers of two and adjacent divisors retain their previous
specialized path. No checks on values supplied by the program were disabled.

<a id="aot-contra-rust-e-c23-com-checagens"></a>

## AOT: against Rust and checked C23

Median (p90) in ms, 12 samples after three warmups. The suite checks all
results and five arithmetic failures. Compilation times production of a
ready executable; execution times the entire process of that binary.

<a id="compilação"></a>

### Compilation

| Workload | Mikasa | Rust | C23 |
| --- | ---: | ---: | ---: |
| Recurrence | 1.26 (1.38) | 47.23 (49.35) | 26.76 (28.24) |
| Addition/subtraction | 1.30 (2.81) | 48.11 (51.64) | 26.72 (28.78) |
| Branch | 1.29 (1.45) | 50.71 (56.54) | 30.45 (32.81) |
| Calls | 1.48 (1.79) | 56.90 (65.36) | 30.36 (39.96) |
| Signed remainder | 1.31 (1.55) | 59.63 (126.80) | 28.99 (30.78) |
| Vector | 1.36 (1.51) | 61.99 (65.19) | 34.26 (35.48) |
| 512 functions | 4.18 (4.46) | 70.55 (75.62) | 57.44 (63.59) |

<a id="execução"></a>

### Execution

| Workload | Mikasa | Rust | C23 |
| --- | ---: | ---: | ---: |
| Recurrence | 35.30 (37.41) | 38.50 (40.38) | 38.53 (38.94) |
| Addition/subtraction | 5.34 (5.47) | 8.99 (9.09) | 8.57 (8.69) |
| Branch | 67.31 (76.03) | 81.32 (84.03) | 81.43 (93.94) |
| Calls | 60.90 (64.76) | 83.60 (90.51) | 77.27 (82.38) |
| Signed remainder | 32.74 (33.70) | 41.80 (46.10) | 41.50 (44.15) |
| Vector | 15.97 (19.48) | 15.92 (19.96) | 16.21 (20.21) |

<a id="aot-comparação-direta-com-c-comum"></a>

## AOT: direct comparison with plain C

Median (p90) in ms. This uses the same fixed inputs, with the C bounds
described in the [previous report](astra-benchmark-2026-12-17.md#direct-comparison-with-plain-c).
Only reference C runs without those explicit checks, based on the
demonstrated safety of those inputs.

| Workload | Mikasa with checks | Plain C, -O3 |
| --- | ---: | ---: |
| Recurrence | 35.50 (37.00) | 38.83 (39.20) |
| Addition/subtraction | 5.37 (5.45) | 8.70 (8.97) |
| Branch | 66.61 (68.97) | 80.76 (82.80) |
| Calls | 63.19 (65.85) | 80.44 (83.06) |
| Signed remainder | 34.25 (35.88) | 41.05 (44.81) |
| Vector | 15.67 (16.77) | 15.87 (16.90) |

<a id="jit-antes-e-depois"></a>

## JIT: before and after

Internal execution (guest machine time including output), 20 pairs
after four warmups. The harness also records preparation and total
process time. Each process runs the workload once; fuel is still finite.

The analysis considers every write to each local. If it cannot prove an
addition, subtraction, or multiplication fits its type, the overflow
check stays. For some nonnegative remainders by a constant of the form
`2^k-1`, it adds groups of `k` bits and corrects the result once, but only
with a proven bound. Differential tests include branches that would
invalidate inference based solely on initialization.

| Workload | Before (ms) | After (ms) | Time saved per pair | Faster pairs |
| --- | ---: | ---: | ---: | ---: |
| Recurrence | 46.90 | 21.71 | 53.63% | 20/20 |
| Addition/subtraction | 11.84 | 12.12 | -2.35% | 5/20 |
| Branch | 87.56 | 83.37 | 4.14% | 18/20 |
| Calls | 91.91 | 91.42 | 0.63% | 12/20 |
| Signed remainder | 44.86 | 43.68 | 2.40% | 18/20 |
| Vector | 25.20 | 25.09 | 0.41% | 13/20 |

In the [direct JIT/AOT run](benchmarks/jit-speed-follow-vs-aot.txt)
for recurrence, median JIT process time was **25.12 ms**, including
preparation and execution, versus **36.60 ms** for the prebuilt AOT
binary. For eight repetitions, the median was **185.97 ms** in one JIT
process versus **288.91 ms** across eight AOT processes. Each scenario
has 11 samples; this result does not extend to the other workloads.

<a id="reproduzir"></a>

## Reproduce

Save the earlier build as a separate binary before building the new
one. Both binaries for the `--jit` step need the `jit` feature enabled.
Cargo's time to build Astra is not measured.

```sh
taskset -c 2 bash scripts/bench_astra_revisions.sh ASTRA_ANTES ASTRA_DEPOIS
taskset -c 2 bash scripts/bench_astra_rust_c.sh ASTRA_DEPOIS
taskset -c 2 bash scripts/bench_astra_rust_c.sh --compare-bounded ASTRA_DEPOIS
taskset -c 2 bash scripts/bench_astra_revisions.sh --jit JIT_ANTES JIT_DEPOIS
taskset -c 2 bash scripts/bench_astra_jit.sh JIT_DEPOIS
```

Raw data: [AOT before/after](benchmarks/native-speed-follow-paired.txt),
[three compilers](benchmarks/native-speed-follow-checked.txt),
[plain C](benchmarks/native-speed-follow-bounded.txt), and
[JIT before/after](benchmarks/jit-speed-follow-paired.txt).
This is not a comparison of all programs, platforms, or C compilers.

With JIT enabled, 732 workspace tests passed (one ignored), and strict
Clippy passed. The tests generate a Windows PE executable but did not
run or measure it in this round.
