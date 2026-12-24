# Native QUIC service ABI

[English](../en/native_services_quic.md)

Referência técnica do ABI compartilhado pelo VM, JIT e AOT hospedado. Consulte o [guia em português](native-services.md) para execução, banco binário, limites e exemplos; os identificadores e descritores abaixo são mantidos iguais ao contrato do runtime.

This is a real QUIC v1 packet/stream service implemented using Quinn and
Rustls TLS 1.3, not TCP framing or a subprocess. The host service dispatcher
must authorize network access before calling it. The synchronous ABI runs
QUIC packet processing on a dedicated two-worker Tokio runtime. A caller
already inside an async Tokio runtime must use a blocking thread to invoke it.

Each operation takes four signed 64-bit integers and a mutable byte bank.
All offsets/lengths are checked; descriptors contain consecutive **little
endian signed i64** values and may be unaligned. String arguments use
strict UTF-8; address strings are explicit numeric socket addresses
(`127.0.0.1:4433` or `[::1]:4433`), not DNS lookups. ALPN, DER, payloads
and close reasons are bytes. Unused arguments are zero. Results are signed
i64; errors are explicit service errors, not sentinel handles or fabricated
success.

All endpoint, connection and stream handles are positive, typed and
non-reused within a service instance. Limits: 32 endpoints, 256 connections
and 1024 total live handles. Per-connection transport is bounded to 64
concurrent streams each direction/type, 256 KiB per-stream receive window,
1 MiB connection receive/send windows, 64 KiB datagram queues. The server
caps pending inbound handshakes and their buffer. Timeout arguments are
1..60000 milliseconds. A timeout does not claim success; the application
may retry cancellation-safe single reads/writes.

## TLS configuration

Server descriptor at `a0` (8 words):
`[bind_offset, bind_len, chain_offset, chain_len, key_offset, key_len,
alpn_offset, alpn_len]`.

Client descriptor at `a0` (6 words):
`[bind_offset, bind_len, roots_offset, roots_len, alpn_offset, alpn_len]`.

Both certificate lists are a concatenation of `u32 little-endian DER length`
followed by exactly that many DER bytes, up to 16 entries and 1 MiB. Server
list is leaf then optional intermediate certificates; key is DER PKCS#8,
SEC1 or PKCS#1 supported by Rustls (1..65536 bytes). Client root list is
the **explicit trust store** if nonempty, otherwise bundled public WebPKI
roots. No insecure certificate bypass, no TLS 1.2 or cleartext, and no 0-RTT.
The TLS server name supplied to connect is verified against the certificate
including chain and validity. ALPN is a single nonempty 1..255 byte ID on
both peers; mismatches reject the handshake. Server authenticates itself to
the client; mutual TLS/client certificates are not provided here.

Connect descriptor at `a1` (4 words):
`[peer_address_offset, peer_address_len, tls_name_offset, tls_name_len]`.
The name is independent of numeric socket address so a private or explicitly
resolved server can still receive correct certificate name validation.

## Operations

| op | operation | a0 | a1 | a2 | a3 | result |
|---:|---|---|---|---|---|---|
| 400 | server endpoint bind | server descriptor offset | 0 | 0 | 0 | endpoint |
| 401 | client endpoint bind | client descriptor offset | 0 | 0 | 0 | endpoint |
| 402 | endpoint local address | endpoint | output offset | capacity | 0 | bytes written |
| 403 | verified connect | endpoint | connect descriptor offset | timeout ms | 0 | connection |
| 404 | accept and complete TLS | endpoint | timeout ms | 0 | 0 | connection |
| 405 | connection remote address | connection | output offset | capacity | 0 | bytes written |
| 406 | close endpoint and invalidate children | endpoint | application error | reason offset | reason length | 0 |
| 407 | close connection and invalidate streams | connection | application error | reason offset | reason length | 0 |
| 410 | open bidirectional stream | connection | timeout ms | 0 | 0 | stream |
| 411 | accept bidirectional stream | connection | timeout ms | 0 | 0 | stream |
| 412 | open unidirectional send stream | connection | timeout ms | 0 | 0 | stream |
| 413 | accept unidirectional receive stream | connection | timeout ms | 0 | 0 | stream |
| 414 | write stream | stream | input offset | input length | timeout ms | positive bytes accepted (can be partial) |
| 415 | read stream | stream | output offset | capacity | timeout ms | bytes read; 0 = EOF |
| 416 | finish sending | stream | 0 | 0 | 0 | 0 |
| 417 | reset send half | stream | application error | 0 | 0 | 0 |
| 418 | stop receive half | stream | application error | 0 | 0 | 0 |
| 419 | release stream (abort unfinished halves) | stream | 0 | 0 | 0 | 0 |
| 420 | send datagram | connection | input offset | datagram length | timeout ms | bytes queued |
| 421 | receive datagram | connection | output offset | capacity | timeout ms | bytes read (0 may be empty datagram) |
| 422 | max datagram payload | connection | 0 | 0 | 0 | bytes; 0 = unsupported |

Address outputs are UTF-8 bytes with exact returned length, no terminator.
Undersized output buffers are rejected without truncation. A too-small
datagram receive buffer retains one pending datagram so the caller may
retry with sufficient capacity. Datagrams are unreliable and not guaranteed
to arrive even when queued successfully. Stream calls are binary-safe and
require nonempty ranges. Write acceptance does not prove peer delivery.
The caller loops on partial writes/reads and explicitly finishes before
releasing a completed sending half. A newly opened QUIC stream becomes
visible to its peer when data or FIN is sent. Error codes are QUIC varints
0..2^62-1; close reasons are up to 1024 bytes. Closing a parent invalidates
all descendant handles; explicit endpoint close waits at most two seconds
for a good-faith QUIC close notification (not a remote-delivery guarantee).
Dropping service state closes endpoints and shuts
down the worker runtime.

The tests exercise localhost TLS with a test-only private CA and localhost
leaf certificate, bidirectional and unidirectional binary streams,
datagrams, malformed arguments, stale handles, timeouts, rejected unknown
CA, rejected wrong hostname and ALPN mismatch. No external network is
required. These tests do not establish HTTP/3, mutual TLS, WebTransport,
DNS resolution, discovery, or interoperability with every external QUIC
implementation.


## Opt-in Mikasa backend interoperability fixture

Run the ignored Rust test `mikasa_quic_echo_peer` in a separate process with
`MIKASA_QUIC_ADDRESS_FILE` set to a fresh absolute output file. It binds
127.0.0.1 with an ephemeral port and writes the resulting numeric address
(no newline), then waits up to 60 seconds for the client.
Use ALPN `mika-quic/1`, TLS name `localhost`, and a trusted-root blob
consisting of a four-byte little-endian length and the bytes in
`crates/astra-vm/tests/fixtures/quic/ca.der` (not the leaf certificate).
The client opens a bidirectional stream, sends bytes
`[0,255,1,0,128,32,9,10,13,0,42]`, calls finish, reads identical bytes
until EOF, releases the stream, then closes the connection. The peer
asserts received bytes and waits for client close before closing itself.
Start a fresh test process for each backend. No other listener is involved.
