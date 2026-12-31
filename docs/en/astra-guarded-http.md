# Guarded HTTP in Astra and Mikasa

[Português (Brasil)](../pt-br/astra-guarded-http.md)

Use this profile when a host intentionally gives a Mikasa script one HTTP origin.
It does not change the behavior of older network and process APIs in ordinary
Astra or Mikasa runs. Legacy APIs are **not** automatically protected: use an
independent execution policy for scripts you do not trust.

This is not an OS sandbox or a general CPU, memory, output, filesystem or process
quota. The loader reads one host-selected source file and admits only named
imports from selected data-only modules and the guarded HTTP function. It does
not resolve script-selected source files, packages or bridges. It rejects
external MocidaUI and compiled artifacts instead of launching them. Top-level `std::` host
intrinsics, host handles, and input are not available in this mode.

## Grant and call

The trusted launcher, not the script, chooses one origin. For a local fixture:
```sh
astra run-guarded --allow-http-origin http://127.0.0.1:8080 examples/mikasa/guarded-http.mika
```
Run only against a local fixture you control. The example's address must match
the CLI grant. Omit the grant to receive a recoverable `http_denied` with no
request. `#[needs(net)]` is static metadata, never a grant. A plain
`astra run` cannot grant `http_guarded`.

`get_text(url, timeout_ms, max_bytes)` returns `Result<Response, String>`.
A successful transport returns the status, success flag, and UTF‑8 body
(including non-2xx except for 3xx, which are refused). The path and query may
vary inside the granted origin. Requests are GET-only; scripts cannot supply
headers, credentials, a proxy, a resolver, or a different TLS policy. Every
3xx response is refused before reading its body. Legacy HTTP and process
functions are not alternatives in this guarded route.

- The exact scheme, canonical hostname and effective port must match. A grant
  cannot have a path other than `/`, a query, fragment, or credentials. Numeric
  loopback is the only permitted plain HTTP destination.
- HTTPS validates certificates and host identity with Rustls and bundled public
  roots (no operating-system certificate retrieval and no private CA override).
  Named HTTPS origins require the
  host to supply an IP with `--http-connect-ip`. The URL hostname is still used
  for TLS identity; no system DNS fallback occurs. The host remains responsible
  for verifying that the chosen address is appropriate to grant.
- Redirects, automatic retries, proxies and automatic decompression are disabled;
  a server that sends compressed content anyway is refused.
- Request limits are 1–30,000 ms, 1–1,048,576 bytes of accumulated response
  body, a 4,096-byte input URL, and 16 attempts per host grant. A body over
  the limit is never returned partially. These are per-request and per-grant
  limits, not a sandbox or whole-program wall-clock bound.
- The async transport has one timeout covering the connection, handshake,
  response headers and body. An embedding host can set `HttpGrant::cancellation_flag()`
  to drop an outstanding HTTP future. The caller checks cancellation before
  work and polls during I/O, not a guarantee of instant process interruption.
  This synchronous VM path rejects use from inside an already-entered Tokio runtime.

Common errors are `http_denied`, `http_invalid_limits`, `http_deadline`,
`http_body_limit`, `http_redirect`, `http_cancelled`, `http_transport`,
`http_unsupported_encoding`, `http_invalid_utf8` and `http_request_budget`.
Error strings do not include credentials, request URLs or server content.

Currently VM scripts can use `astra run-guarded`. The separate generated-Rust
profile supports a deliberately smaller, explicit subset:

```sh
mikasa run-guarded-rust --allow-http-origin http://127.0.0.1:8080 examples/mikasa/guarded-http.mika
```

It accepts one source file with exactly the named `get_text` import, an
argument-free `main`, and a single match on a literal URL, timeout and size.
Each unguarded `Ok`/`Err` arm prints supported literals, the response fields,
or the error text, optionally using ordinary `{}` placeholders.
Other code is rejected before starting `rustc` or making a request;
the full Rust transpiler, project config, Cargo hooks, external packages and
legacy process/network functions are not consulted. Compiling this profile
requires a trusted host Rust compiler and linker on `PATH`.

The resulting native Rust process has no grant or HTTP library. It sends a
fixed request marker to the launching Mikasa process, which brokers the same
bounded request and sends back only the result. Omitting the grant sends
`http_denied` without network I/O. The grant is never serialized or exposed
in the generated code or its environment. This is not a standalone
network-enabled executable or an OS sandbox.

## Explicit guarded JIT profile

With a Mikasa binary built with the optional `jit` feature, use the same
single-call source:

```sh
mikasa jit-guarded --allow-http-origin http://127.0.0.1:8080 examples/mikasa/guarded-http.mika
```

The checked source is translated to fresh Wasm and compiled to machine code
with Wasmtime/Cranelift. The generated program branches on the single
guarded request and selects the corresponding print fragments. The only
guest imports are that request and bounded output; there is no guest import
of networking, processes, arbitrary libraries, or WASI. The launching host
holds the grant and uses the same timeout, byte cap and origin policy as
the VM and generated Rust profiles. No interpreter, Cargo, or Rust compiler
is invoked. An installed binary missing the optional JIT feature refuses
the command, rather than falling back.

## Explicit hosted native AOT profile

On Windows or Linux x86-64, the same closed source can also run through
Astra's direct machine-code emitter:

```sh
mikasa aot-guarded --allow-http-origin http://127.0.0.1:8080 examples/mikasa/guarded-http.mika
```

`mikasa run --allow-http-origin ORIGIN FILE` starts the same launcher. `mikasa run --guarded-http FILE` runs it with every request denied, and `mikasa build --guarded-http FILE` writes the worker image, which holds no grant and cannot run alone.

The default child is a native Windows PE on Windows or a Linux ELF on
Linux, both x86-64. From Windows, pass `--wsl` only to explicitly select a
Linux ELF in the installed Ubuntu WSL distro. An unavailable target or WSL
does not silently fall back.

The generated process is a temporary pipe worker, not a standalone HTTP
executable. It has no grant, URL, network access, Rust runtime or Wasmtime:
the launching Mikasa process makes the one authorized request. The native
program consumes status and UTF-8 body through the existing checked 1 MiB
byte bank, then runs the selected branch. Multiline bodies and embedded NUL
are preserved. The worker receives data only over the inherited pipe.

Do not substitute ordinary `mikasa run --backend rust`, unguarded `mikasa jit`, standalone
Mikasa Native, or owned artifacts for these explicit profiles.
