# Hybrid grep: repeat measurements and release-profile experiment

The standard release remains unchanged. The second-pass reproducible hybrid
scanner/dispatch is measured from source `59c4c60`, compared to `004f472` in
matched randomized rounds. All supplied inputs, stdout and exit statuses were
checked against independent expected results before and after timings.

## Default release outcome

- Main 28.8 MB literal fixture: Mikasa 6.555 ms, previous 6.783 ms,
  Blood bgrep 7.520 ms, ripgrep 11.679 ms. Independent 40-sample confirmation:
  Mikasa 7.238 ms, previous 7.092 ms, Blood bgrep 8.113 ms, ripgrep 12.073 ms.
  Mikasa has the lower median and p95 than Blood in both runs, but its own
  revision-to-revision median varies narrowly in the confirmation.
- All 13 supplemental default-release medians improve on the previous
  executable, including small mixed (3.879 -> 3.017 ms), small sparse
  (3.427 -> 2.646 ms), small no-match (3.724 -> 2.839 ms), large mixed
  (12.862 -> 12.430 ms), sparse (7.502 -> 6.487 ms), and no-match
  (7.428 -> 6.562 ms). Blood still leads small, sparse, no-match,
  shift-to-sparse and stdin workloads. This is not a universal speed ranking.
- The primary JSON projection comparison initially showed 51.225 vs 46.649 ms.
  The independent [40-sample repeat](grep-hybrid-json-confirmation.json)
  measured 47.867 vs 47.591 ms (p95 57.769 vs 58.638 ms). The apparent
  9.8% regression did not persist; the JSON projection engine was unchanged.

## Thin LTO: measured, not adopted

We built the exact hybrid source again with `CARGO_PROFILE_RELEASE_LTO=thin`
(default features, no custom `RUSTFLAGS`). It passed 58 matched CLI checks and
seven public backend-example comparisons (native, VM and generated Rust).
Both binary builds retain maximum referenced glibc symbol version 2.39 on this
build host; no change to linker flags or platform compatibility was introduced.

| Primary workload | Default hybrid median (ms) | Thin LTO median (ms) |
| --- | ---: | ---: |
| JSON field projection | 50.765 | 48.060 |
| JSON filter/projection | 45.533 | 44.946 |
| Literal search | 7.144 | 7.027 |
| AWK field projection | 6.567 | 6.508 |

The [complete primary experiment](grep-hybrid-lto-experiment.json) and
[13 supplemental cases](grep-hybrid-lto-variants.json) retain every sample,
median, p95, and loss as well as gains. In the small/sparse/no-match cases,
most LTO gains were only 0-4%, and some dense/density-changing cases regressed.
Blood remains faster on the cases the second pass was intended to close.
Thin LTO also increased executable size from 43,859,544 to 44,157,592 bytes
and required rebuilding dependencies (4m13s on this host); it reduced the
ELF relative relocation count from 53,214 to 50,064. These small, inconsistent
runtime gains do not justify making it the default build profile. Exact
versions, source and binary hashes, flags, and receipt hashes are in
[build provenance](grep-hybrid-lto-build.json).
