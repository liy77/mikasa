# QUIC networking (@quic)

**Recommended API:** [QUIC classes](native-quic-classes.md), with independent instances and managed Buffers.

[English](en/native_services_quic.md) · [Português (Brasil)](pt-br/native_services_quic.md)

The `@quic` module implements real QUIC v1 over UDP using Quinn and Rustls TLS 1.3. It provides encrypted connections, independent reliable ordered byte streams (bidirectional and unidirectional), and unreliable QUIC datagrams. It is not raw UDP, a TCP tunnel or HTTP/3. Import functions from `@quic` (alias `quic`); use `@buffer` for binary data and descriptors.

## Backends

| Backend | Execution |
| --- | --- |
| Astra VM and owned VM | Shared native service implementation, not Rust transpilation. |
| Astra JIT | Same service implementation; requires Astra built with the `jit` feature. |
| Astra hosted AOT | Checked x86-64 machine code in an actual PE/ELF process, with a runtime broker via `astra native-services`. |
| Freestanding AOT | QUIC requires the broker; standalone `astra native` mode cannot execute these services. |

Hosted AOT supports Windows x64 and Linux x86-64. On Windows, `--wsl` runs an ELF guest but sockets remain on the Windows broker. Run only trusted programs: these shared services access the host network, not the guarded sandbox. Two dedicated Tokio workers process packets; service calls are synchronous and bounded, and native workers do not share service state. See [shared native services](native-services.md) and [TCP/UDP sockets](native_services_net.md).

## First example: bind a client endpoint

This complete program binds a client to an ephemeral loopback port, configures ALPN and bundled WebPKI roots, and closes the endpoint. It does not yet connect or perform TLS.

```mika
import { buffer_write_text, buffer_write_i64, buffer_get } from @buffer
import { quic_client, quic_local_addr, quic_endpoint_close } from @quic

func main() {
    bind_len = buffer_write_text(0,"127.0.0.1:0")
    alpn_len = buffer_write_text(32,"mika-quic/1")
    buffer_write_i64(64,0)
    buffer_write_i64(72,bind_len)
    buffer_write_i64(80,0)
    buffer_write_i64(88,0)
    buffer_write_i64(96,32)
    buffer_write_i64(104,alpn_len)
    endpoint = quic_client(64)
    println(endpoint > 0)
    n = quic_local_addr(endpoint,128,64)
    println(n > 0)
    println(buffer_get(128))
    println(quic_endpoint_close(endpoint,0,0,0) == 0)
}
```

Expected output: `true`, `true`, `49` (ASCII first byte of the IPv4 address), `true`. For a full verified connection and exchange, use the [tested loopback example](../examples/native/service_quic_loopback.mika).

## Byte bank and descriptors

All parameters and returns are `int` (signed 64-bit). The private binary bank has 1,048,576 bytes and all accesses are checked. Offsets and lengths are byte counts, not Unicode character indices. `buffer_write_text(offset,value)` writes UTF-8 and returns the byte length; `buffer_set(offset,value)` writes one byte; `buffer_write_i64(offset,value)` writes an eight-byte little-endian descriptor word. Keep descriptors, referenced input and output buffers separate.

Addresses are numeric UTF-8 socket addresses, e.g. `127.0.0.1:4433` or `[::1]:4433`. On bind, port 0 requests an ephemeral port (query it with `quic_local_addr`). The TLS name in a connect descriptor is independent of the numeric address. ALPN, DER, payloads and close reasons are binary data. There is no trailing NUL in returned addresses.

Each descriptor consists of consecutive little-endian signed i64 words; the table offsets are relative to the start of that descriptor, which may be unaligned.

### Client descriptor (48 bytes)

Pass its initial bank offset to `quic_client`.

| Relative byte offset | Field |
| ---: | --- |
| 0 | bind address offset |
| 8 | bind address length |
| 16 | trusted root list offset |
| 24 | trusted root list length (0 selects bundled WebPKI roots) |
| 32 | ALPN ID offset |
| 40 | ALPN ID length (1–255 bytes) |

### Server descriptor (64 bytes)

Pass its initial bank offset to `quic_server`.

| Relative byte offset | Field |
| ---: | --- |
| 0 | bind address offset |
| 8 | bind address length |
| 16 | server certificate chain list offset |
| 24 | server certificate chain list length |
| 32 | private key DER offset |
| 40 | private key DER length |
| 48 | ALPN ID offset |
| 56 | ALPN ID length (1–255 bytes) |

### Connect descriptor (32 bytes)

Pass its initial bank offset as the second parameter of `quic_connect`.

| Relative byte offset | Field |
| ---: | --- |
| 0 | remote numeric address offset |
| 8 | remote address length |
| 16 | TLS server name offset |
| 24 | TLS server name length (1–253 UTF-8 bytes) |

### TLS, certificates and ALPN

Certificate lists contain one or more records, each **four-byte unsigned little-endian DER length followed by exactly that many DER bytes**. There is no count, delimiter, PEM header, padding or NUL terminator. Maximum 16 certificates and 1 MiB per list. For a certificate of N bytes, write the four-byte length at the list start and the DER at offset+4; its list length is N+4. Do not use `buffer_write_i64` for that four-byte header or you may overwrite the first certificate bytes.

A server chain starts with the leaf, followed by optional intermediates; the private key is DER PKCS#8, SEC1 or PKCS#1 supported by Rustls, 1–65,536 bytes. A nonempty client root list replaces the bundled trust store; an empty list selects public WebPKI roots, not disabled verification. The client verifies chain, validity and the TLS server name. Both peers must agree on a single ALPN ID, 1–255 bytes. TLS 1.3 only; no plaintext, insecure certificate bypass or 0-RTT. Server authentication is supported, but client certificates and mutual TLS are not exposed. Use your private CA certificate as a trust anchor; never use the published test private key in production.

## Complete API reference

All signatures below use int parameters and return int. Op is the underlying `native_service` opcode, not a parameter to the wrapper; unused ABI arguments are zero. A descriptor or reason parameter is a byte-bank offset. The handle must have the appropriate kind: endpoint, connection or stream. A timeout is 1–60,000 ms.

| Op | Function | Successful return and purpose |
| ---: | --- | --- |
| 400 | `quic_server(descriptor)` | positive server endpoint handle; bind with certificate/key |
| 401 | `quic_client(descriptor)` | positive client endpoint handle; bind with trust configuration |
| 402 | `quic_local_addr(handle, offset, capacity)` | bytes written; endpoint local address |
| 403 | `quic_connect(endpoint, descriptor, timeout_ms)` | positive connection handle after verified TLS |
| 404 | `quic_accept(endpoint, timeout_ms)` | positive connection handle after accepting and completing TLS |
| 405 | `quic_remote_addr(handle, offset, capacity)` | bytes written; connection peer address |
| 406 | `quic_endpoint_close(handle, error_code, reason, length)` | 0; close endpoint and invalidate descendants |
| 407 | `quic_connection_close(handle, error_code, reason, length)` | 0; close connection and invalidate its streams |
| 410 | `quic_open_bidi(handle, timeout_ms)` | positive bidirectional stream handle from connection |
| 411 | `quic_accept_bidi(handle, timeout_ms)` | positive incoming bidirectional stream handle |
| 412 | `quic_open_uni(handle, timeout_ms)` | positive send-only stream handle |
| 413 | `quic_accept_uni(handle, timeout_ms)` | positive receive-only stream handle |
| 414 | `quic_write(handle, offset, length, timeout_ms)` | positive bytes accepted; may be partial |
| 415 | `quic_read(handle, offset, capacity, timeout_ms)` | bytes read; 0 = end of stream |
| 416 | `quic_finish(handle)` | 0; finish sending normally (FIN) |
| 417 | `quic_reset(handle, error_code)` | 0; reset send half |
| 418 | `quic_stop(handle, error_code)` | 0; stop receive half |
| 419 | `quic_stream_close(handle)` | 0; release handle, abort unfinished halves |
| 420 | `quic_datagram_send(handle, offset, length, timeout_ms)` | bytes queued; unreliable datagram on connection |
| 421 | `quic_datagram_read(handle, offset, capacity, timeout_ms)` | bytes read; 0 can be an empty datagram |
| 422 | `quic_datagram_max(handle)` | maximum datagram payload bytes; 0 = unsupported |

## Client and server workflows

**Client:** write client descriptor → `quic_client` → write connect descriptor → `quic_connect` → open/accept streams or exchange datagrams. Only a completed verified TLS handshake returns a connection handle.

**Server:** load chain/key → write server descriptor → `quic_server` → inspect bound address if necessary → `quic_accept` → open/accept streams or exchange datagrams. A server can accept multiple connections. Use separate processes for a local client/server to avoid blocking both sides in one synchronous service instance.

**Bidirectional streams:** opener calls `quic_open_bidi`, peer calls `quic_accept_bidi`. The opened stream is visible to the peer only after data or FIN is sent. Loop on partial writes until all bytes are accepted and on reads until the application message is complete or EOF (0). QUIC streams preserve byte ordering, not message boundaries; design framing when necessary.

**Unidirectional streams:** opener calls `quic_open_uni` and may only write/finish/reset. Receiver calls `quic_accept_uni` and may only read/stop. A reply needs a separate stream or a bidirectional stream.

Call `quic_finish` after the final write to signal FIN. This closes the sending half, not the receiving half. `quic_reset` aborts sending; `quic_stop` tells the remote side to stop sending. `quic_stream_close` releases the handle and aborts unfinished halves. Stream reads/writes require nonempty ranges. Write acceptance does not prove application-level peer delivery.

**Datagrams:** query `quic_datagram_max`, then send a payload no larger than that limit and receive individual datagrams. They are unreliable and unordered. An empty datagram is allowed (0 on receive is not EOF). An undersized receive buffer is rejected without truncation, with one pending datagram retained internally.

**Cleanup:** release completed streams, close their connection with `quic_connection_close(connection,0,0,0)`, then close its endpoint with `quic_endpoint_close(endpoint,0,0,0)`. Application error codes are QUIC varints 0..2^62−1; reasons are up to 1024 bytes. Closing a parent invalidates all descendants. Explicit endpoint close waits up to two seconds for a best-effort close notification; there is no guarantee of delivery. Dropping execution state closes endpoints and stops the worker runtime.

## Errors and limits

QUIC errors (invalid arguments or handle kinds, TLS validation failure, timeout, stream/network failure) are explicit service errors. They propagate as execution failures in the current VM/JIT/AOT gateway: **there is no negative QUIC error-code return or catchable timeout status in the wrapper**. A successful zero is meaningful only where specified above. Individual stream reads/writes are cancellation-safe at the service level, but the current gateway reports their errors rather than enabling an in-program retry. Undersized output ranges never silently truncate.

| Diagnostic | What to check |
| --- | --- |
| QUIC byte-bank range / buffer too small | Offsets, lengths and descriptor fields, output capacity |
| QUIC connect/TLS verification | Peer address, TLS name, trust CA, validity dates, ALPN |
| QUIC timeout | Listener/UDP reachable and peer actually sending data/FIN |
| QUIC invalid handle | Correct handle kind and not previously closed |
| QUIC stream has no writable/readable half | Direction and whether finish/reset/stop already closed it |
| Datagram unsupported/too large | Query `quic_datagram_max` or use a stream |

Each service instance supports 32 endpoints, 256 connections and 1024 live handles total. IDs are positive and not recycled. Transport advertises limits of 64 incoming bidirectional and 64 incoming unidirectional streams per connection; 256 KiB per-stream receive window, 1 MiB connection receive/send windows, 64 KiB datagram queues. Pending server handshakes and buffers are bounded.

## Run the tested loopback fixture

The [complete Mikasa QUIC client](../examples/native/service_quic_loopback.mika) exchanges exact binary bytes `[0,255,1,0,128,32,9,10,13,0,42]` and prints ten true lines on success.

1. Create a fresh temporary working directory and copy the test-only [CA certificate](../crates/astra-vm/tests/fixtures/quic/ca.der) into it as `ca.der`. Do not install the test CA in your system trust store.
2. Compile the peer with `cargo test --locked -p astra-vm --test native_quic_service --no-run`. In a separate terminal set environment variable `MIKASA_QUIC_ADDRESS_FILE` to the absolute path of `peer.addr` in your temporary directory. From the repository run `cargo test --locked -p astra-vm --test native_quic_service -- --ignored --exact mikasa_quic_echo_peer`. It binds 127.0.0.1 on an ephemeral port, writes its numeric address to the file, and waits 60 seconds for a client. Wait until the file is nonempty.
3. From that temporary directory use the repository source path and Astra on PATH. Pick one command:

```sh
astra run /path/to/repo/examples/native/service_quic_loopback.mika
astra run --owned /path/to/repo/examples/native/service_quic_loopback.mika
astra jit /path/to/repo/examples/native/service_quic_loopback.mika
astra native-services /path/to/repo/examples/native/service_quic_loopback.mika
```

Start a fresh peer and address file for each backend. The test requires the client to finish, read its echo, release the stream and close the connection/endpoint. No external network or credentials are required. The separate Rust service tests cover bidirectional and unidirectional streams, datagrams, malformed inputs, stale handles, timeouts, rejected unknown CAs, incorrect TLS names and ALPN mismatch.

Not implemented here: HTTP/3, WebTransport, DNS resolution, discovery, mutual TLS, arbitrary asynchronous task API.

## High-level API

These helpers use text or managed objects from [@buffer](native_services_buffer.md), without manually choosing global offsets. Handles and status codes follow the same low-level contract.

- `quic_client_on(address: &str, alpn: &str, roots: Buffer) -> int`
- `quic_connect_to(endpoint: int, address: &str, name: &str, timeout_ms: int) -> int`
- `quic_local_into(handle: int, data: Buffer) -> int`
- `quic_read_into(handle: int, data: Buffer, timeout_ms: int) -> int`
- `quic_write_from(handle: int, data: Buffer, timeout_ms: int) -> int`
