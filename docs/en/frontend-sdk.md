# Paired frontend SDK (opt-in)

[Português (Brasil)](../pt-br/frontend-sdk.md)

A full Mikasa compiler process includes the parser, runtime, GPU, network,
WASM and other libraries. Loading those components is unnecessary for `jq`,
`grep`/`rg`, `awk`, `fd` and `du`. The paired SDK's lightweight `mikasa`
executable runs the same `mikasa-tools` crate used by the full compiler and
Astra; it never launches the core for an explicit host tool. Other invocations
forward the original arguments, working directory, environment and streams
to a pinned compiler executable in the same directory. Unix uses process
replacement (`exec`); Windows waits and preserves the child exit status.

Build a complete opt-in package from a checkout with initialized submodules:

```sh
python3 scripts/build-frontend-sdk.py --out dist/mikasa-frontend-sdk \
    --archive dist/mikasa-frontend-sdk.tar.gz --with-lsp
./dist/mikasa-frontend-sdk/bin/mikasa --version
./dist/mikasa-frontend-sdk/bin/mikasa grep -F WARN messages.txt
./dist/mikasa-frontend-sdk/bin/mikasa run examples/mikasa/astra-hello.mika
```

On Windows use `--archive dist/mikasa-frontend-sdk.zip` and the `.exe` in the
package. The script builds the real release compiler, Astra and frontend,
checks copied executable SHA-256s and stages the complete package before
publishing the output directory. `sdk.json` records the revision, target,
version-pinned core filename and all executable hashes. Keep `bin/` together;
do not rename or move the pinned core independently. The package can be
extracted and its `bin` directory added to PATH just like the regular SDK.

This is an opt-in deployment route while paired release and updater integration
are evaluated. The existing standalone `cargo build --release --bin mikasa`
artifact, single-file release downloads, and legacy installer remain unchanged.
In the paired SDK, `mikasa update` explicitly refuses to overwrite only the
pinned core; install a complete newly built/extracted package instead. This
prevents a frontend/core version mismatch. No external process is launched
for direct host tools, even when the compiler executable is absent.

## Original measured Linux WSL2 package (history)

The packaged frontend is benchmarked separately from the legacy standalone
compiler; it is not a renamed tool-only test binary. The actual compiler,
Astra, and frontend were built from source, the SDK was archived and then
extracted, and the comparison harness verified the installed manifest and
binary hashes. All output bytes and exit codes were checked independently.

- [Four standard CLI workloads](../benchmarks/cli-tools-frontend-sdk.json)
- [All 13 grep workloads](../benchmarks/grep-frontend-sdk-variants.json)
- [Six compiler delegation measurements](../benchmarks/frontend-sdk-delegation.json)
- [Build provenance, package hashes and loader metrics](../benchmarks/frontend-sdk-build.json)

On this host the frontend reduced the direct launcher from 43.9 MB to 4.28 MB
and ELF relative relocations from 53,249 to 12,465. The standard literal
grep median was 6.918 ms (the standalone baseline was 8.126 ms, ripgrep
12.856 ms, Blood bgrep 9.427 ms). The frontend improved on the standalone
baseline in all 13 supplemental tests, beat both external rivals in eight,
and beat Blood in nine. Large no-match, sparse, no-match and shift-to-sparse
were slower than Blood in that run; small no-match was slightly slower
than ripgrep. The compiler delegation measurements show roughly 0.9–1.3 ms
additional startup latency, which is why the paired package remains opt-in.
The frontend and compiler cannot be compared as if they were the same
distribution; these receipts identify their packaging explicitly.

Linux validated direct tools, delegated check/run/build/init/doctor/help/version,
an emitted native ELF, and a Node-API addon loaded by actual Node. Windows
validated the frontend/tools and delegation using a separately built compatible
core, including native PE and Node-API output; the actual complete candidate
SDK receipt and all performance claims above are Linux-only.

## Historical grep: positional sparse scout

The update uses bounded lookahead with positional reads. The selected version
admits scouting only after 1 MiB of sustained sparse output, reducing the
overhead at transitions to dense input. The real frontend was rebuilt; the
previous SDK's core and Astra are pinned in the measured package. This is
not a complete rebuild of the new compiler.

- 20 samples: 13/13 medians against Blood and ripgrep; p95 against Blood in 11/13.
- Independent 40-sample confirmation: 12/13 against Blood and 13/13 against
  ripgrep (Blood led large no-match, 8.93 vs 9.41 ms).
- An earlier run with no tracked compiler jobs at the start also showed 13/13;
  both rounds of the selected implementation overlapped an external build.
- The four standard workloads also led by median in this round, with verified
  output and status. Delegating to the same core added around 1-1.3 ms.

This is not a universal speed guarantee. See the individual receipts:

- [Selected round](../benchmarks/grep-scout-formal-v2-concurrent.json)
- [Independent confirmation](../benchmarks/grep-scout-confirm-v2-concurrent.json)
- [Four CLI workloads](../benchmarks/grep-scout-primary-v2-concurrent.json)
- [Delegation](../benchmarks/grep-scout-delegation-v2-concurrent.json)
- [Historical provenance and hashes](../benchmarks/grep-scout-v2-build.json)


## Current complete SDK

A complete SDK rebuilt at revision `6c1281f` led Blood and ripgrep on all
13 median grep workloads in both [40-sample rounds](../benchmarks/grep-sdk-6c-main.json)
and the [separate repeat](../benchmarks/grep-sdk-6c-repeat.json). Its p95
led Blood in 11/13 and 13/13 cases respectively. All four [primary CLI
workloads](../benchmarks/grep-sdk-6c-primary.json) also led by median in a
20-sample run. The current full standalone executable led Blood in 4/13
medians in its [separate grep run](../benchmarks/grep-standalone-6c.json).
These measurements include startup and describe this host and workload only.
[SDK manifest and receipt hashes](../benchmarks/grep-scout-build.json) and
[compiler delegation](../benchmarks/grep-sdk-6c-delegation.json) preserve
the package identity and all samples.
