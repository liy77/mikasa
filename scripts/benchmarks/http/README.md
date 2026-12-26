# @http on loopback

[Recorded samples](../../../docs/benchmarks/http-loopback-2026-12-26.json) · [Class reference](../../../docs/en/native-http-classes.md) · [Português](../../../docs/pt-br/native-http-classes.md)

## Reproduce on Linux x86-64

Start in the repository root with the pinned lson-src submodule, stable Rust, a C compiler, Python 3, libcurl development headers and a matching Blood compiler and source checkout. The recorded run used Blood v0.0.22 (source 0d07ddcf89721ce27cff19f8a346029fc0f28937). The [compiler reproduction guide](../native/README-four.md) identifies the release archive. The build script stages the matching std and pkg sources in a temporary workspace. It never modifies the Blood checkout.

```sh
set -eu
h=scripts/benchmarks/http
out=$(mktemp -d)
blood=/absolute/path/to/blood
src=/absolute/path/to/blood-source
cargo build --locked --release -p astra-vm --bin astra
cargo build --locked --release --target-dir target --manifest-path "$h/Cargo.toml"
cc -O3 -std=c17 "$h/client.c" -lcurl -o "$out/c-client"
sh "$h/build-blood.sh" "$blood" "$src" "$out/blood-client"
python3 "$h/runner.py" --precise target/release/precise --astra target/release/astra \
  --blood "$out/blood-client" --blood-compiler "$blood" --curl "$out/c-client" \
  --samples 15 --revision "$(git rev-parse HEAD)" --out "$out/results.json"
```

## What one sample means

The runner serves a fixed binary body on an ephemeral port at 127.0.0.1. It accepts exactly one HTTP/1.1 connection per client process. Each client checks status 200, buffers every body, and prints the accumulated bytes. A status error, wrong aggregate, different request path, disconnect or timeout fails the run. Body contents are not hashed in the timing loop.

After 100 warm-up GETs, the server times the interval from just before sending response 101 to just before sending response 1,101. This covers 1,000 complete sequential exchanges, including the next request's arrival and server parsing. The final reply is a sentinel and is included in the byte total. Each sample reports elapsed nanoseconds divided by 1,000. The published median is across samples, not the median latency of individual requests. The separate process time includes startup, all requests and shutdown. Run order is shuffled with seed 42. Keep other work off the machine during measurement.

- **Mikasa Precise** compiles client.mika with the repository's mikasa-precise translator and Cargo release profile. Its @http import resolves to mikasa-http.
- **Mikasa Astra VM** executes astra.mika in the release interpreter, including class dispatch, handles and close calls. The harness substitutes the allocated port. Its executable size is the whole interpreter.
- **Blood** uses the pooled HTTP reactor with loopback and plaintext enabled for this fixture. **C** reuses one dynamically linked libcurl easy handle with a reusable output buffer. **Python** uses http.client and reports the interpreter executable. Executable sizes exclude shared libraries. All clients run on the same machine with no external network, proxy or TLS.

The [pre-change receipt](../../../docs/benchmarks/http-baseline-2026-12-26.json) is historical context from 9 rounds at 741c230. Its runner used the same timing boundaries and omitted the order log. Compare rivals within a single receipt. Results depend on host scheduling and do not measure HTTPS, WAN latency, concurrency, AOT services or server throughput.

The [intermediate run](../../../docs/benchmarks/http-intermediate-2026-12-26.json) preceded the single-frame optimization and remains reference-only. In that run C led the 4 KiB case. In the final run the Precise median was lower than C by 3.3%, 1.6% and 8.2% for 64 B, 4 KiB and 64 KiB, respectively. Precise won 10, 9 and 14 of the 15 paired rounds against C. The VM remained slower than C in all three cases. Small differences on loopback can change between runs.

For source-hash verification, the Windows staging step wrote a final CRLF after the last line of Cargo.toml, astra.mika, build.rs, client.c, client.mika, client.py, main.blood, main.rs and package.blood. The committed fixtures use LF throughout. The receipts preserve the exact bytes measured. To check those hashes, change only the final LF to CRLF in memory for those nine files.
