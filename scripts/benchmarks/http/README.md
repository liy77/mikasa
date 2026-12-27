# @http on loopback

[Recorded samples](../../../docs/benchmarks/http-aot-2026-12-27.json) · [Class reference](../../../docs/en/native-http-classes.md) · [Português](../../../docs/pt-br/native-http-classes.md)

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
  --samples 21 --revision "$(git rev-parse HEAD)" --out "$out/results.json"
```

## What one sample means

The runner serves a fixed binary body on an ephemeral port at 127.0.0.1. It accepts exactly one HTTP/1.1 connection per client process. Each client checks status 200, buffers every body, and prints the accumulated bytes. A status error, wrong aggregate, different request path, disconnect or timeout fails the run. Body contents are not hashed in the timing loop.

After 100 warm-up GETs, the server times the interval from just before sending response 101 to just before sending response 1,101. This covers 1,000 complete sequential exchanges, including the next request's arrival and server parsing. The final reply is a sentinel and is included in the byte total. Each sample reports elapsed nanoseconds divided by 1,000. The published median is across samples, not the median latency of individual requests. The separate process time includes startup, all requests and shutdown. Run order is shuffled with seed 42. Keep other work off the machine during measurement.

- **Mikasa Precise** compiles client.mika with the repository's mikasa-precise translator and Cargo release profile. Its @http import resolves to mikasa-http.
- **Mikasa Astra VM** runs checked.mika in the release interpreter. **Mikasa Native AOT** compiles the same program to x86-64 machine code and runs the ELF with HTTP services provided by the Astra host. The loop includes the inter-process calls. Neither compilation nor process startup is in the timed interval. Each allocated port changes the executable, so the receipt includes the size and SHA-256 of each guest in addition to the launcher.
- Both use send_checked(200), which buffers the full body, checks status and returns its size in one call. The **Astra VM send** and **Native AOT send** rows run astra.mika, which obtains a response handle, reads status and body length, and closes it. Each program reuses its request.
- **Blood** uses the pooled HTTP reactor with loopback and plaintext enabled for this fixture. **C** reuses one dynamically linked libcurl easy handle with a reusable output buffer. **Python** uses http.client and reports the interpreter executable. Executable sizes exclude shared libraries. All clients run on the same machine with no external network, proxy or TLS.

The caller-thread HTTP driver may poll for up to 96 µs during bursts of short exchanges. This trades CPU for lower wall time. The receipt records process_cpu_ns separately using child user and system CPU time, including startup and warm-up. It excludes the server. These measurements cover sequential HTTP/1.1 on loopback. HTTPS, WAN latency and concurrent throughput need separate experiments.

On Linux x86-64 the launcher can pass a sealed, one-page memfd to its compiled guest. Scalar calls use the page only when the broker is listening. The broker waits up to 16 µs and the guest spins for at most 8,192 pause instructions before requesting a blocking pipe reply. The guest can read immutable status, size, kind and protocol for the last buffered response locally. Closing a handle invalidates this entry. A buffered close accepted during this window is processed before the next operation or before the broker parks. Data transfers and unrecognized handles still use the host. The [original AOT receipt](../../../docs/benchmarks/http-native-2026-12-26.json) used the pipe for every invocation. Its results are historical.

The chart covers only HTTP/1.1. HTTP/2 over TLS and HTTP/3 over QUIC have separate functional tests in crates/astra-vm/tests/native_http_server.rs. Do not extrapolate these timings to other protocols or to other native workloads.

## Historical measurements

The [immediate close run](../../../docs/benchmarks/http-close-2026-12-27.json) still allocated a vector for each returned single-integer record. Native send lagged C on 64 B and 64 KiB and the VM at every size. The current compiler returns a single integer field in a register.

The [first mailbox run](../../../docs/benchmarks/http-mailbox-2026-12-26.json) predates immediate close coalescing. Its send_checked medians led C, Blood and the interpreter at every size. The ordinary native send path still trailed C at 64 KiB and the interpreter at 4 and 64 KiB.

The [baseline](../../../docs/benchmarks/http-baseline-2026-12-26.json), [intermediate run](../../../docs/benchmarks/http-intermediate-2026-12-26.json) and [first pooled client](../../../docs/benchmarks/http-loopback-2026-12-26.json) are reference-only. The last of these used the ordinary send method for the VM, which trailed C at all three sizes. Compare clients within one receipt. Scheduling can change small differences between runs.

For the baseline, intermediate and first pooled receipts only, Windows staging wrote a final CRLF after the last line of Cargo.toml, astra.mika, build.rs, client.c, client.mika, client.py, main.blood, main.rs and package.blood. The recorded hashes preserve those bytes.
