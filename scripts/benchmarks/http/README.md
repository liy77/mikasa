# @http on loopback

[HTTP/1.1](../../../docs/benchmarks/http1-2026-12-27.json) · [HTTP/2](../../../docs/benchmarks/http2-2026-12-30.json) · [HTTP/3](../../../docs/benchmarks/http3-2026-12-27.json) · [Class reference](../../../docs/en/native-http-classes.md) · [Português](../../../docs/pt-br/native-http-classes.md)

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
  --samples 11 --revision "$(git rev-parse HEAD)" --out "$out/results.json"
```

For TLS, compile client.c against a libcurl with the requested protocol. Use the matching shared library path for the fingerprint. The recorded HTTP/2 client uses system libcurl. For HTTP/3 this machine used the libcurl-impersonate shared build in curl_cffi 0.17.1. The C executable calls libcurl directly. Its link command was `cc -O3 -std=c17 "$h/client.c" -Wl,-rpath,"$PWD" -L. -l:curl-h3.so -l:libpython3.14.so.1.0 -o c-h3` with the wheel's _wrapper.abi3.so staged as curl-h3.so.

```sh
for version in 2 3; do
  client="$out/c-client"
  library=/usr/lib/x86_64-linux-gnu/libcurl.so.4
  samples=31
  if [ "$version" = 3 ]; then
    client=./c-h3
    library=./curl-h3.so
    samples=7
  fi
  python3 "$h/secure.py" --protocol "$version" --server target/release/secure-server \
    --precise target/release/precise --astra target/release/astra \
    --curl "$client" --curl-library "$library" --samples "$samples" \
    --revision "$(git rev-parse HEAD)" --out "$out/http$version.json"
done
```

The secure runner uses the local Mikasa server with test-only certificate fixtures. It checks protocol, connection identity, route and request count before accepting a sample. Both sides verify the selected protocol. The initial handshake is outside the measured interval. Blood and Python here have plaintext HTTP/1.1 clients only. Compare clients within each table. The Python HTTP/1.1 fixture and the secure server have different costs.

The receipts were recorded on a shared Windows machine under WSL2, with every runner and child process restricted to the same logical CPUs using `taskset -c 0,2,4,6,8,10,12,14`. During the 2026-12-27 series the host also ran other work. Individual runs can differ substantially. The recorded numbers describe this machine and these library builds, including the QUIC implementation and the guest-to-host service call. They do not establish an ordering across systems.

## What one sample means

The runner serves a fixed binary body on an ephemeral port at 127.0.0.1. It accepts exactly one HTTP/1.1 connection per client process. Each client checks status 200, buffers every body, and prints the accumulated bytes. A status error, wrong aggregate, different request path, disconnect or timeout fails the run. Body contents are not hashed in the timing loop.

After 100 warm-up GETs, the server times the interval from just before sending response 101 to just before sending response 1,101. This covers 1,000 complete sequential exchanges, including the next request's arrival and server parsing. The final reply is a sentinel and is included in the byte total. Each sample reports elapsed nanoseconds divided by 1,000. The published median is across samples, not the median latency of individual requests. The separate process time includes startup, all requests and shutdown. Run order is shuffled with seed 42. Keep other work off the machine during measurement.

- **Mikasa Precise** is the historical generated-Rust client. main.rs keeps the Rust that the former Precise translator emitted for client.mika at aff7a2b1 and builds it with the Cargo release profile against mikasa-http.
- **Mikasa Astra VM** runs checked.mika in the release interpreter. **Mikasa Native AOT** compiles the same program to x86-64 machine code and runs the ELF with HTTP services provided by the Astra host. The loop includes the inter-process calls. Neither compilation nor process startup is in the timed interval. Each allocated port changes the executable, so the receipt includes the size and SHA-256 of each guest in addition to the launcher.
- Both use send_checked(200), which buffers the full body, checks status and returns its size in one call. The **Astra VM send** and **Native AOT send** rows run astra.mika, which obtains a response handle, reads status and body length, and closes it. Each program reuses its request.
- **Blood** uses the pooled HTTP reactor with loopback and plaintext enabled for this fixture. **C** reuses one dynamically linked libcurl easy handle with a reusable output buffer. **Python** uses http.client and reports the interpreter executable. Executable sizes exclude shared libraries. All clients run on the same machine with no external network or proxy.

The caller-thread HTTP driver may poll for up to 96 µs during bursts of short exchanges. This trades CPU for lower wall time. The receipt records process_cpu_ns separately using child user and system CPU time, including startup and warm-up. It excludes the server. These measurements cover sequential requests on loopback. WAN latency and concurrent throughput need separate experiments.

On Linux x86-64 the launcher can pass a sealed, one-page memfd to its compiled guest. Scalar calls use the page only when the broker is listening. The broker waits up to 40 µs. The guest polls at most 393,216 times for HTTP send and send_checked and 131,072 times for other calls, with one pause instruction every 128 polls, before requesting a blocking pipe reply. After a pipe response the next wait is shorter, with periodic probes for faster replies. The guest can read immutable status, size, kind and protocol for the last buffered response locally. Closing a handle invalidates this entry. A buffered close accepted during this window is processed before the next operation or before the broker parks. Data transfers and unrecognized handles still use the host. The [original AOT receipt](../../../docs/benchmarks/http-native-2026-12-26.json) used the pipe for every invocation. Its results are historical.

The [previous HTTP/1.1 run](../../../docs/benchmarks/http-aot-2026-12-27.json) predates the dedicated hosted connection and adaptive mailbox.

## Direct HTTP/2 path (2026-12-30)

Buffered HTTP/2 GET and HEAD requests over HTTPS in the VM and Native AOT now go through Hyper on the calling thread. Mikasa Precise still uses reqwest on a background runtime. These series ran on the same Ryzen 7 5700G under WSL2 with the same CPU affinity and no builds or other benchmarks alongside. The revision suffix `+direct-http2` marks the working tree committed with the receipts.

Median µs per GET over 31 rounds ([receipt](../../../docs/benchmarks/http2-2026-12-30.json)):

| Client | 64 B | 4 KiB | 64 KiB | CPU ms per process at 64 B |
| --- | ---: | ---: | ---: | ---: |
| Mikasa Native AOT | 152.6 | 154.4 | 205.3 | 361 |
| Native AOT send | 154.1 | 152.7 | 207.1 | 363 |
| Mikasa Astra VM | 156.4 | 156.3 | 204.5 | 200 |
| Astra VM send | 161.9 | 162.8 | 210.1 | 206 |
| Mikasa Precise | 268.4 | 273.0 | 292.2 | 185 |
| C libcurl | 185.5 | 186.7 | 243.4 | 107 |

The [repeat](../../../docs/benchmarks/http2-repeat-2026-12-30.json) gave 147.0 µs for Native AOT and 182.5 µs for libcurl at 64 B. The table uses the first series. Lower latency costs CPU: at 64 B the VM used 1.9× and Native AOT 3.4× the process CPU time of libcurl. Mikasa Precise remains slower than libcurl at every size.

The [interleaved comparison](../../../docs/benchmarks/http2-compare-2026-12-30.json) ran the reqwest build (`32140224`) and the new build in the same 21 rounds:

| Body | Mikasa Native AOT | Native AOT send | Mikasa Astra VM | Astra VM send |
| --- | ---: | ---: | ---: | ---: |
| 64 B | 172.3 → 148.0 (-14.1%) | 171.6 → 151.5 (-11.7%) | 174.4 → 154.2 (-11.6%) | 182.2 → 160.7 (-11.8%) |
| 4 KiB | 177.7 → 152.8 (-14.0%) | 178.3 → 154.1 (-13.6%) | 178.8 → 156.4 (-12.5%) | 186.4 → 162.8 (-12.7%) |
| 64 KiB | 241.7 → 204.4 (-15.4%) | 240.0 → 204.8 (-14.6%) | 240.1 → 204.5 (-14.8%) | 247.3 → 210.9 (-14.7%) |
| 1 MiB | 997.3 → 936.8 (-6.1%) | 980.4 → 944.0 (-3.7%) | 974.9 → 921.4 (-5.5%) | 988.0 → 933.1 (-5.6%) |

### Where the time goes

```sh
python3 "$h/profiler.py" --server target/release/secure-server --precise target/release/precise \
  --astra target/release/astra --curl "$out/c-client" --revision "$(git rev-parse HEAD)" --out "$out/profile.json"
python3 "$h/compare.py" --server target/release/secure-server --before /path/to/old/astra --after target/release/astra \
  --before-revision OLD --after-revision NEW --samples 21 --out "$out/compare.json"
```

`profiler.py` reads per-thread counters from `/proc` and samples stacks with an `LD_PRELOAD` library, so it works without `perf`. Use unstripped executables. Profiles ([before](../../../docs/benchmarks/http2-profile-before-2026-12-30.json), [after](../../../docs/benchmarks/http2-profile-2026-12-30.json)) are diagnostics.

- Before the change, 55% to 82% of the wall-clock samples of the hosted clients were inside or right after system calls, which include the polling for the reply. Mikasa Precise made about 5 voluntary context switches per GET across its threads.
- The 70 µs gap between Native AOT and the VM in the 2026-12-27 receipt did not reappear. With the reqwest path both took about 170 µs at 64 B and about 240 µs at 64 KiB. The old receipt predates `2d25f247`, which lengthened the guest's wait for HTTP calls, and libcurl itself was about 50 µs slower at 64 B in it. The measurements do not separate those two causes.
- The remaining AOT cost is CPU. In the same profile the guest spun for about 146 µs per GET at 64 B, and at 64 KiB it blocked on the pipe 0.36 times per GET.
- With the fixed window, the VM client writes 1.0 times per 64 KiB GET instead of 2.1.

The [prototype experiments](../../../docs/benchmarks/http2-experiments-2026-12-30.json) guided these choices:

- An adaptive window cost 26 µs at 64 KiB against a fixed one. Polling the connection inline saved about 1 to 5 µs up to 64 KiB.
- 64 KiB frames helped at 64 KiB (226 → 195 µs) and hurt at 1 MiB (935 → 1436 µs), so the default frame size stays.
- Without client polling, 64 B went from 143 to 173 µs and used less than half the CPU. A 600 µs budget changed little.
- Without guest spinning, AOT went from 149 to 166 µs at 64 B and from 206 to 221 µs at 64 KiB. Raising the budget to about one million polls saved 4 µs at 64 KiB for 5% more CPU, and a longer broker window changed nothing measurable. The mailbox settings stay as they were.

## Historical measurements

The [2026-12-27 HTTP/2 series](../../../docs/benchmarks/http2-2026-12-27.json) used reqwest for buffered HTTP/2 over 9 rounds and is reference-only.

The [first HTTP/1.1 series](../../../docs/benchmarks/http1-busy-2026-12-27.json) and [first HTTP/2 series](../../../docs/benchmarks/http2-busy-2026-12-27.json) used the same revision and settings during heavy host activity. The entire TCP comparison was repeated when load fell. The HTTP/1.1 table uses the second full series, including slower results. The QUIC comparison ran once. On this machine the C HTTP/3 client took about 21.5 ms per GET at 64 B and 4 KiB. This outlier is specific to the recorded configuration. The experiment does not identify its cause.

The [immediate close run](../../../docs/benchmarks/http-close-2026-12-27.json) still allocated a vector for each returned single-integer record. Native send lagged C on 64 B and 64 KiB and the VM at every size. The current compiler returns a single integer field in a register.

The [first mailbox run](../../../docs/benchmarks/http-mailbox-2026-12-26.json) predates immediate close coalescing. Its send_checked medians led C, Blood and the interpreter at every size. The ordinary native send path still trailed C at 64 KiB and the interpreter at 4 and 64 KiB.

The [baseline](../../../docs/benchmarks/http-baseline-2026-12-26.json), [intermediate run](../../../docs/benchmarks/http-intermediate-2026-12-26.json) and [first pooled client](../../../docs/benchmarks/http-loopback-2026-12-26.json) are reference-only. The last of these used the ordinary send method for the VM, which trailed C at all three sizes. Compare clients within one receipt. Scheduling can change small differences between runs.

For the baseline, intermediate and first pooled receipts only, Windows staging wrote a final CRLF after the last line of Cargo.toml, astra.mika, build.rs, client.c, client.mika, client.py, main.blood, main.rs and package.blood. The recorded hashes preserve those bytes.
