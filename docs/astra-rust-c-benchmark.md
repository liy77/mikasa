# Mikasa (native Astra) vs. Rust vs. C

[Portuguese edition](pt-br/astra-rust-c-benchmark.md)

Building an executable and running it are separate measurements. This benchmark uses Mikasa's **native AOT** backend: Astra writes ELF directly without a VM, JIT, Cargo, or external linker. The [December 17, 2026 round](astra-benchmark-2026-12-17.md) also compares plain C, an earlier revision, and JIT, and includes a vector workload.

The Astra compiler executable is prepared before benchmarking.

<a id="reproduzir"></a>

## Reproduce

Linux x86-64, Bash, Rust, and a C23 compiler with `<stdckdint.h>` (e.g. GCC 14). From the repository root:

```sh
git submodule update --init lson-src
cargo build --locked --release -p astra-vm --bin astra
bash scripts/bench_astra_rust_c.sh --smoke target/release/astra
taskset -c 2 bash scripts/bench_astra_rust_c.sh target/release/astra | tee bench.log
```

Replace 2 with an available CPU. The smoke test only validates output and errors. To select compilers, pass the rustc and cc paths in that order after the Astra binary. The script records CPU affinity, Astra's SHA-256, versions, raw nanosecond samples, and medians and p90 in microseconds. Pass --case links before the Astra path to measure only the collection workload, or supply another case name. Python is not required.

<a id="protocolo"></a>

## Protocol

- [Five scalar programs in each of the three languages](../scripts/benchmarks/native) run 12 million iterations each: modular recurrence, conditional addition/subtraction, data-dependent branch, nested calls, and variable-sign remainders. An additional program chains 512 functions and times only compilation because the optimizer can compute the full result before execution. The collection workload (links) appears below.
- Signed 64-bit integers. Rust: `rustc --edition=2021 -C opt-level=3 -C overflow-checks=yes -C panic=abort`. Standard C: `cc -std=c23 -O3`, no external library. C uses ckd_add, ckd_sub, and ckd_mul and checks the divisor before %. Counters bounded by 12 million cannot overflow. No compiler receives inlining restrictions or host-specific optimizations.
- Before timing, all three executables must reject MAX + 1, MIN - 1, MAX * 2, MIN % -1, and 123 % 0. Errors must yield an arithmetic diagnostic and no numeric output. Valid programs must print exactly the expected result. Passing does not establish memory safety equivalence.
- Each phase discards three warm-ups and collects 12 samples. Each of six compiler-order permutations is used twice. Median is the mean of positions 6 and 7; p90 is position 11 in ascending order. A monotonic clock measures full processes. Compilation includes source reads, new executable output, and the Rust and C linkers. Execution includes process startup and printing one line. Every artifact runs and is checked; verification is not timed.
- Files and compilers are already on disk, with warm system caches. Timing excludes incremental compilation, downloads, tool builds, and JIT preparation and execution. The programs do not compare complete applications, networking, concurrency, or library compatibility.

<a id="resultados"></a>

## Results

Linux 6.18.64 x86-64, AMD EPYC 9V74, logical CPU 8, Rust 1.100.1 (LLVM 23.1.5), GCC 14.2.0. Times in **milliseconds**: median (p90). Other hosts may differ. Lower is better.

<a id="compilação-de-um-executável-novo"></a>

### Compilation of a new executable

| Program | Mikasa | Rust | C23 |
| --- | ---: | ---: | ---: |
| Recurrence | 1.665 (2.524) | 62.327 (85.789) | 35.736 (49.617) |
| Addition and subtraction | 1.546 (1.611) | 61.225 (89.551) | 34.777 (36.392) |
| Branch | 1.581 (1.728) | 53.445 (91.158) | 36.719 (37.929) |
| Nested calls | 1.620 (1.715) | 53.625 (55.088) | 37.117 (37.615) |
| Signed remainders | 1.612 (2.391) | 54.028 (59.480) | 37.930 (39.573) |
| 512 functions | 6.466 (9.374) | 91.027 (100.086) | 100.253 (106.500) |

<a id="execução-dos-binários-prontos"></a>

### Execution of prebuilt binaries

| Program | Mikasa | Rust | C23 |
| --- | ---: | ---: | ---: |
| Recurrence | 44.883 (51.434) | 49.317 (58.597) | 48.532 (57.909) |
| Addition and subtraction | 6.792 (6.818) | 10.728 (11.542) | 10.577 (10.792) |
| Branch | 85.053 (87.337) | 87.661 (89.339) | 84.505 (88.300) |
| Nested calls | 95.107 (95.953) | 105.741 (121.999) | 96.478 (97.613) |
| Signed remainders | 52.958 (55.574) | 55.886 (63.642) | 61.763 (68.342) |

Astra had the lowest compile median for all six programs. Execution medians were lower than Rust in five cases and lower than C23 in four. **Addition and subtraction showed the clearest gain:** 36.7% less time than Rust and 35.8% less than C23, with no overlap in observed ranges. In the branch case, C23 beat Mikasa by 0.55 ms, but ranges overlapped. Other workloads also overlapped except nested calls between Mikasa and Rust. This does not guarantee results for other programs or CPUs.

In the [measurement before promotion of locals to registers](benchmarks/native-fc35784.txt) (fc35784), Astra medians were 51.641 ms (recurrence), 11.028 ms (add/subtract), 95.047 ms (branch), 95.734 ms (calls), and 53.204 ms (signed remainders). Relative to that round, the first three fell by about 13%, 38%, and 11%, and the last two changed by less than 1%. Compile medians moved from 1.52–1.61 ms to 1.55–1.67 ms for smaller programs and 6.08 to 6.47 ms for 512 functions. These rounds used a shared host; their differences do not isolate an individual transformation.

[Three-compiler comparison samples](benchmarks/native-comparison.txt). The measured Astra version includes native optimization 62f2cd4, with optional JIT disabled. The full compiler SHA-256 is in the samples file.

<a id="confirmação-com-o-verificador-de-empréstimos-atualizado"></a>

### Confirmation with the updated borrow checker

In the [second measurement](benchmarks/native-confirmation.txt), an independent build with the 37a972e borrow checker and JIT disabled generated the same six executables byte for byte. All six compile and five execution comparisons repeated the median ordering. C remained slightly ahead on the branch, with variation greater than the median difference. Another build was running on different CPUs of the same host during confirmation.

| Program | Mikasa | Rust | C23 |
| --- | ---: | ---: | ---: |
| Recurrence | 44.080 (45.227) | 48.710 (49.762) | 48.352 (49.289) |
| Addition and subtraction | 7.630 (7.734) | 12.024 (12.206) | 11.679 (12.215) |
| Branch | 85.993 (91.026) | 88.719 (91.231) | 84.886 (88.460) |
| Nested calls | 95.786 (102.829) | 103.619 (105.214) | 96.521 (98.487) |
| Signed remainders | 52.964 (54.021) | 54.830 (55.703) | 60.271 (61.708) |

The table shows **execution**. Compile times for the five smaller programs were 1.54–1.68 ms with Astra, 53.78–56.66 ms with Rust, and 34.91–38.64 ms with C23. For 512 functions they were 6.62 ms, 103.42 ms, and 108.69 ms respectively.

<a id="controle-separado-c-com-operadores-simples"></a>

## Separate control: C with plain operators

```sh
taskset -c 2 bash scripts/bench_astra_rust_c.sh --c-control
```

This control alternates two versions of the same C sources: the main benchmark version and one that replaces only the checked-arithmetic header with plain operators. It times execution alone, with 3 warm-ups and 12 samples per version. Both must print the same result. This is a separate round: compare its columns with each other, not another round. Error cases do not use the control header.

Fixed input bounds prevent overflow in C even without the checks. All divisions have strictly positive divisors. The index ranges from 0 to 11,999,999; additionally:

- **Recurrence:** 0 ≤ x < 2,147,483,647, and the largest intermediate is below 3.6 × 10¹⁵.
- **Addition and subtraction:** 0 ≤ x ≤ 1,056,767 and the accumulator cannot exceed 12,000,000 times that value.
- **Branch:** 0 ≤ x < 1,000,033. Even the largest product plus the index stays under 84 million.
- **Calls:** 0 ≤ x < 1,000,003 at every step; multiplying by 31 and adding the index stays under 44 million.
- **Signed remainders:** |x| < 1,000,003, absolute difference below 86 million, and |accumulator| ≤ 12,000,000 × 255.

All ten C programs (five per version) were also compiled and run outside timing with `-std=c23 -O3 -pedantic-errors -Wall -Wextra -Werror -fsanitize=undefined -fno-sanitize-recover=all`.

| Program | Checked C23 | Plain-operator C23 |
| --- | ---: | ---: |
| Recurrence | 48.481 (49.385) | 48.292 (65.403) |
| Addition and subtraction | 10.796 (10.987) | 10.279 (10.798) |
| Branch | 84.160 (86.078) | 86.620 (87.378) |
| Nested calls | 95.479 (99.474) | 95.202 (101.400) |
| Signed remainders | 60.570 (61.438) | 51.733 (70.863) |

In the [control round](benchmarks/native-c-control.txt), checking overhead varied by program. On signed remainders, for example, the version without explicit checks had the lowest median. Checked C results should not be generalized to all C builds.

<a id="coleção-travessia-de-um-vetor-de-índices"></a>

## Collection: traversing a vector of indices

```sh
taskset -c 7 bash scripts/bench_astra_rust_c.sh --case links target/release/astra
```

All three versions start with an empty vector, append 65,536 64-bit integers, and shuffle indices with Sattolo's algorithm and the same seed. Each index points to the next in a single cycle. Traversal performs 4 million dependent reads over 512 KiB. It adds the visited indices and the final index: 131068846558. The sum includes 61 full laps and 2,304 additional steps. Execution includes creation, shuffling, traversal, and output, not just reads. The C vector doubles via realloc and checks accesses through computed indices. Rust and Mikasa use native vectors; their allocation strategies need not match.

[One round of the case](benchmarks/native-links-f0437d2.txt), Astra f0437d2, Linux x86-64, logical CPU 7, GCC 14.2.0, Rust 1.100.1. Milliseconds, median (p90), 12 samples per cell:

| Phase | Mikasa | Rust | Checked C23 |
| --- | ---: | ---: | ---: |
| Compile | 1.487 (1.659) | 65.751 (106.724) | 36.615 (40.828) |
| Run | 15.399 (15.451) | 15.660 (15.897) | 15.458 (15.715) |

Mikasa and C execution differed by only 0.059 ms (0.38%). Observed ranges overlap across all three languages, so this round does not establish that Mikasa is faster for collections. Other jobs were running on different CPUs of the same host. The preceding scalar tables do not include this workload.
