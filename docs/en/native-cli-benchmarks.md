# Reproducing the native CLI benchmarks

[Português (Brasil)](../pt-br/native-cli-benchmarks.md)

The machine-readable measurement receipt is [benchmarks/cli-tools.json](../benchmarks/cli-tools.json). The [published charts](https://liy77.github.io/mikasa/docs/benchmarks/#cli-tools) use its verified results directly. These are end-to-end measurements of four small, precisely defined CLI operations, not rankings of every feature of every tool or language.

## Build and run

Build Mikasa in release mode on the benchmark host, not in debug mode. Provide actual rival binaries; do not time wrappers that initiate downloads or builds on each invocation. All executables and data should be on comparable local filesystems. On WSL, for example, use the Linux filesystem rather than the mounted Windows volume. Stop concurrent builds before timing.

```sh
cargo build --locked --release --bin mikasa
python3 scripts/bench_native_cli.py \
    --mikasa target/release/mikasa \
    --revision "$(git rev-parse HEAD)" \
    --jq /path/to/jq --bjq /path/to/bjq \
    --ripgrep /path/to/rg --bgrep /path/to/bgrep \
    --gawk /usr/bin/gawk --bawk /path/to/bawk \
    --workspace /path/to/local/benchmark-workspace \
    --rows 400000 --samples 20 --warmup 3 \
    --output docs/benchmarks/cli-tools.json
```

The script generates deterministic UTF-8 JSON Lines, message logs, and comma-delimited fields, including escaped JSON, non-ASCII strings and empty fields. It independently generates the exact expected bytes for the four workloads. Each competitor must exit successfully and match expected byte length and SHA-256 both before and after timing. Missing rivals remain skipped; incompatible or incorrect results remain errors and get no timing.

Each measured run starts a fresh process, reads the same file, performs the same operation and writes stdout to the null device. Input generation and correctness hashing are not timed. The script alternates rivals in seeded, shuffled order, performs warmups, and records every wall-time sample, the median and nearest-rank p95. This is warm-cache process latency, not a cold-disk benchmark. The receipt stores host CPU, logical CPUs, RAM, OS, filesystem, locale, candidate commit, exact argument vectors, versions and executable hashes.

When the native fixed-string grep enters its parallel pipeline, it starts eligible large files (at least 16 MiB, with three or more worker slots available) with two reusable workers. Low-output chunks grow to 512 KiB; an observed chunk emitting at least half its input bytes widens the pipeline to the host cap (up to four), retaining ordered output. Ordinary blocks remain 256 KiB below 64 MiB and 512 KiB above. The hybrid release first scans reusable sequential blocks up to 128 KiB (4 KiB minimum). On a file at least 8 MiB, a chunk emitting at least one eighth of its input enters the worker pipeline; four consecutive chunks emitting less than one thirty-second drain it and return to sequential scanning. It allows at most two parallel sessions per file, shares the same descriptor and pending bytes, and avoids thread startup on small and sparse scans. Unambiguous single-path or stdin literal invocations can also bypass command-tree construction; all other forms go through the canonical parser. Record this policy with `--mikasa-grep-available-parallelism N --mikasa-grep-adaptive --mikasa-grep-hybrid` (metadata only). For a matched earlier revision, add `--baseline-mikasa /path/to/previous --baseline-revision COMMIT`; its samples share the same randomized rounds and input, with a separate baseline result.

## Rival versions and official sources

Use the versions recorded in the receipt; a new release is a new measurement, not a drop-in replacement for historical numbers. Stable rival binaries verified for the Dec 24 comparison include:

| Utility | Version | Official source |
| --- | --- | --- |
| jq | 1.8.2 | [jqlang release](https://github.com/jqlang/jq/releases/tag/jq-1.8.2) |
| ripgrep | 15.1.0 | [BurntSushi release](https://github.com/BurntSushi/ripgrep/releases/tag/15.1.0) |
| GNU awk | 5.3.2 | [GNU gawk](https://www.gnu.org/software/gawk/) / the benchmark host's Ubuntu package |
| Blood bjq | 0.1.2 | [anomalyco tap formula](https://github.com/anomalyco/homebrew-tap/blob/master/bjq.rb) |
| Blood bgrep | 0.1.9 | [anomalyco tap formula](https://github.com/anomalyco/homebrew-tap/blob/master/bgrep.rb) |
| Blood bawk | 0.1.3 | [anomalyco tap formula](https://github.com/anomalyco/homebrew-tap/blob/master/bawk.rb) |

The Blood x86-64 Linux archives were verified against the checksums in the official distribution formula:

- [bjq 0.1.2 archive](https://anoma.ly/release/bjq/files/8757312032b4f1be78102a0773683cab7369937d70bacd451622c1c1d7fa939e/bjq-0.1.2-linux-x64.tar.gz), SHA-256 8757312032b4f1be78102a0773683cab7369937d70bacd451622c1c1d7fa939e.
- [bgrep 0.1.9 archive](https://anoma.ly/release/bgrep/files/329abdc0d96467cb97d56cbfdc4f8c64dff051c97ae284deccbf1e81ac6d37fb/bgrep-0.1.9-linux-x64.tar.gz), SHA-256 329abdc0d96467cb97d56cbfdc4f8c64dff051c97ae284deccbf1e81ac6d37fb.
- [bawk 0.1.3 archive](https://anoma.ly/release/bawk/files/49ce3d651b142fc0a16c5d56e4fbb58f33e96eda275df0b1e77d1195aadc63b9/bawk-0.1.3-linux-x64.tar.gz), SHA-256 49ce3d651b142fc0a16c5d56e4fbb58f33e96eda275df0b1e77d1195aadc63b9.

The official Blood project and compiler sources are [anomalyco/blood](https://github.com/anomalyco/blood). These are its actual distributed CLI utilities, not reimplementations of Blood in another language. The receipt also records SHA-256 of every executable used.

The hybrid release is measured in the [current matched receipt](../benchmarks/cli-tools.json), [independent repeat](../benchmarks/grep-confirmation.json) and [thirteen supplemental workloads](../benchmarks/grep-variants.json): small mixed, sparse, dense and no-match files, large files, changing densities, variable records and redirected stdin. All executables must produce identical output and exit status; no-match returns status 1. The [build provenance](../benchmarks/grep-hybrid-build.json) identifies the exact native binaries, while the [live grep tables](https://liy77.github.io/mikasa/docs/lib-grep/#grep-verification) display every measured result.

Historically, the [matched adaptive grep release](../benchmarks/cli-tools-0c9fb6b.json) reduced median latency from 9.681 to 8.825 ms in the main 28.8 MB fixture (Blood bgrep: 8.938 ms). The independent 40-sample [confirmation](../benchmarks/grep-adaptive-confirmation.json) gave 9.988 vs 10.901 ms baseline and 9.776 ms Blood; this narrow competitor lead changed between runs. The [historical supplemental results](../benchmarks/grep-adaptive-variants.json) and [historical build provenance](../benchmarks/grep-adaptive-build.json) retain all outcomes.

## Historical SDK and standalone grep (WSL2)

On the recorded Ryzen 7 5700G WSL2 host, a complete SDK built at revision
`6c1281f` led Blood and ripgrep on the median in all 13 grep workloads in
both [40-sample rounds](../benchmarks/grep-sdk-6c-main.json) and the
[separate repeat](../benchmarks/grep-sdk-6c-repeat.json). Its p95 beat Blood
in 11/13 and 13/13 cases respectively. The matching full standalone compiler
led Blood in 4/13 medians in its own [40-sample run](../benchmarks/grep-standalone-6c.json).
Startup is included; the two execution profiles must not be conflated. These
results describe the tested inputs and machine, not universal rankings.

## Interpret the charts

Lower elapsed time is better for the exact operation measured. jq, bjq, ripgrep, bgrep, GNU awk and bawk support features outside the Mikasa CLI subset; these are not included in the tests. A win or loss on one deterministic input cannot prove a universal language or tool speed ranking.

To independently test the harness's fixture construction, output verification and percentile calculation:

```sh
cd scripts
python3 -B -m unittest test_bench_native_cli -v
```

## Current compact grep frontend (Linux overlay)

The native host-tool frontend uses the real Mikasa grep engine without loading
its sibling compiler core. The tested executable was **3.05 MiB** (3,202,024
bytes), smaller than the exact Blood bgrep and ripgrep executables below.
The separate compiler core was 47,975,376 bytes and was not timed. The frontend
is not the whole SDK or a freestanding Mikasa-generated AOT program.

Two randomized, interleaved rounds of 30 samples on the cloud Linux x86-64
overlay filesystem verified exact output and exit status on all 13 workloads.
Mikasa beat both rivals in 6/13 and 8/13 median comparisons. The coalesced
record-copy optimization and changed block size preserve CRLF, arbitrary bytes
and unterminated-line behavior; the two rounds do not establish a general
speedup over the preceding frontend. Losses and rejected experiments remain
recorded. This is not comparable to the earlier WSL2 measurements.

[First round](../benchmarks/grep-compact-coalesced-first-2026-12-25.json) · [Repeat](../benchmarks/grep-compact-coalesced-repeat-2026-12-25.json) · [Build, hashes and rejected experiments](../benchmarks/grep-compact-provenance-2026-12-25.json).

## Verified executable sizes

The original CLI receipts did not record all executable sizes. The [verified size evidence](../benchmarks/executable-sizes-verified.json) recovers the exact rival binaries from their official Linux distributions and joins them to historical data **only by identical SHA-256** (the timings remain unchanged). These are uncompressed executable bytes, not the download archive, installed package, or compiler size.

| Executable | Bytes | Size |
| --- | ---: | ---: |
| Blood bgrep 0.1.9 | 4,451,248 | 4.25 MiB |
| ripgrep 15.1.0 | 5,445,512 | 5.19 MiB |
| Blood bjq 0.1.2 | 3,533,512 | 3.37 MiB |
| jq 1.8.2 | 2,267,912 | 2.16 MiB |
| Blood bawk 0.1.3 | 1,489,752 | 1.42 MiB |
| GNU awk 5.3.2-1ubuntu1 | 897,616 | 876.58 KiB |

A compact CLI frontend and the full Mikasa compiler are different artifacts. Compare the **actual executable timed in each row**; a smaller frontend does not make the compiler core or entire SDK that size.
