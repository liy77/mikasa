# Benchmark: native Astra and Rust

[Portuguese edition](pt-br/astra-rust-benchmark.md)

See also the [comparison with C23 and Rust](astra-rust-c-benchmark.md),
which uses the same four programs and an extra case with negative values.

On Linux x86-64 with Bash 5, Rust, and a system linker:

```sh
git submodule update --init lson-src
cargo build --locked --release -p astra-vm --bin astra
taskset -c 2 bash scripts/bench_astra_rust.sh target/release/astra | tee astra-rust.log
```

Replace `2` with an available CPU. The script writes paired sources to a
temporary directory, alternates which language goes first, discards three
warmup rounds, and reports the median, p90, minimum, and maximum of 11
samples per stage. The timed section does not invoke Cargo.

- **Compilation:** each sample measures the process that produces a new
  executable. The Rust command includes the linker; Astra emits ELF directly.
- **Execution:** a prebuilt executable, one process, and one print per sample.
  Both versions run the same algorithm with checked 64-bit arithmetic.
  Rust uses `-C opt-level=3 -C overflow-checks=yes -C panic=abort`, with
  inlining and other optimizations enabled, without `target-cpu=native`.
  The script compares every run's result and checks, outside the timed
  section, that both fail on `i64::MAX + 1`.
- **Compile scaling:** 512 distinct functions, all called by `main`.
  The result is checked, but execution is not timed: a compiler may
  eliminate the work at compile time.

## Baseline: commit `64074bb`

Linux 6.18.64, AMD EPYC 9V74, logical CPU 8, Rust 1.100.1 / LLVM 23.1.5.
Times are in milliseconds, median (p90). Each execution workload has
12 million iterations.

| Workload | Astra compile | Rust compile | Astra run | Rust run |
|---|---:|---:|---:|---:|
| Recurrence with remainder | 1.770 (1.998) | 63.420 (87.450) | 61.831 (85.975) | 59.417 (76.897) |
| Addition, subtraction, and condition, no remainder | 1.903 (2.310) | 63.184 (92.924) | 13.724 (13.748) | 11.073 (11.170) |
| Data-dependent condition | 1.776 (2.140) | 62.576 (78.654) | 107.079 (110.881) | 85.772 (88.182) |
| Nested calls | 1.827 (2.056) | 58.435 (68.692) | 93.759 (94.584) | 101.475 (102.681) |
| 512 functions, compile only | 6.232 (8.084) | 88.536 (137.432) | — | — |

Astra compiled faster on all five workloads. Rust had the lower median in
three of four execution workloads, while Astra led on nested calls. The
recurrence timing ranges overlap. The test does not measure incremental
builds, real applications, libraries, other targets, or the VM. These results
do not establish that either compiler or language is universally faster.

<a id="backend-otimizado-commit-c8b1208"></a>

## Optimized backend: commit `c8b1208`

The protocol and host were unchanged. Astra was rebuilt in an isolated build
directory. All four checksums, the scaling case result, and the overflow
failure matched.

| Workload | Astra compile | Rust compile | Astra run | Rust run |
|---|---:|---:|---:|---:|
| Recurrence with remainder | 1.601 (3.507) | 56.680 (311.331) | 53.480 (54.715) | 51.885 (53.188) |
| Addition, subtraction, and condition, no remainder | 1.582 (1.704) | 55.549 (59.066) | 11.197 (11.558) | 11.365 (11.554) |
| Data-dependent condition | 1.847 (3.710) | 64.149 (100.205) | 94.139 (101.596) | 88.816 (104.340) |
| Nested calls | 1.608 (1.713) | 59.094 (59.890) | 98.804 (101.687) | 108.626 (131.337) |
| 512 functions, compile only | 6.192 (9.023) | 97.227 (102.545) | — | — |

In this round, median Astra compilation took 1.58–1.85 ms for the four
small programs, versus 55.55–64.15 ms for Rust. For 512 functions, it took
6.19 versus 97.23 ms. These measurements are for new executables, not
incremental builds. The p90 values show variation on the shared host.

Compared with baseline Astra, median execution time with the new backend
fell by 13.5% for recurrence, 18.4% for addition/subtraction, and 12.1% for
the condition. Nested calls were 5.4% slower than baseline Astra, though
their median was 9.0% below Rust's in the final round. Astra and Rust timing
ranges overlapped in all four cases. These small benchmarks do not support
a general claim of faster execution.
