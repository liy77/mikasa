# Native WebSocket (`@ws`)

[Português (Brasil)](../pt-br/native_services_ws.md)

[Native services](native-services.md) · [TCP](native_services_tcp.md) · [TLS](native_services_tls.md) · [HTTP](native_services_http.md)

`@ws` is Astra's RFC 6455 WebSocket library: client and server, UTF-8 text, binary messages, ping/pong, closing handshake, and WSS via rustls. It uses tungstenite for the handshake, client masking, frame validation and fragmented message reassembly. No subprocess, simulated protocol or transpilation fallback. The old implementation remains available as `@ws_legacy` and bare `ws`.

The same API is available in the VM, ownership-checked VM, optional JIT and broker-backed x86-64 AOT. AOT executes PE/ELF machine code; the broker owns sockets and TLS. This is not freestanding AOT support. This is unrestricted host network capability: only run trusted programs. Guarded mode does not grant this API.

## Import and run

```mika
import { ws_connect_url, ws_send_string, ws_recv, ws_close, ws_drop } from @ws
import { buffer_get, buffer_read_i64 } from @buffer
```

The complete [ws_server.mika](../../examples/native/ws_server.mika) and [ws_client.mika](../../examples/native/ws_client.mika) examples use only loopback 127.0.0.1:9876. Start the server in one terminal, then the client in another. They exchange text, binary bytes, ping/pong and close frames.

```sh
astra run examples/native/ws_server.mika
astra run examples/native/ws_client.mika
```

For native AOT with the broker, run in the two terminals:

```sh
astra native-services examples/native/ws_server.mika
astra native-services examples/native/ws_client.mika
```

Use `astra run --owned` or `astra jit` on the same files to select the other backends. JIT requires the `jit` build feature.

## Byte bank and handles

Each execution owns a bounds-checked 1,048,576-byte bank. Offsets, lengths, capacities and handles are i64. Use `@buffer` for bytes and text; UTF-8 has no NUL terminator. Positive handles are library-local, opaque, and never reused. Up to 64 listeners/connections are simultaneously open. Helpers accepting `&str` write to a caller-supplied scratch offset rather than a hidden range. Check all results before using lengths or handles. Invalid bank ranges trap.

## Complete API

| Signature | Op | Successful return |
| --- | ---: | --- |
| `func int ws_connect(url: int, length: int, timeout_ms: int)` | 760 | Positive connected handle; bundled trust roots for WSS. |
| `func int ws_connect_ca(url: int, length: int, timeout_ms: int, ca_descriptor: int)` | 760 | Positive connected WSS handle; add one explicitly trusted DER CA. |
| `func int ws_listen(address: int, length: int)` | 761 | Positive plain WS listener handle. |
| `func int ws_listen_tls(address: int, length: int, chain_descriptor: int, key_descriptor: int)` | 762 | Positive WSS listener handle. |
| `func int ws_accept(listener: int, timeout_ms: int)` | 763 | Positive handshaken connection handle. |
| `func int ws_send_text(handle: int, offset: int, length: int)` | 764 | UTF-8 payload byte count. |
| `func int ws_send_binary(handle: int, offset: int, length: int)` | 765 | Binary payload byte count. |
| `func int ws_ping(handle: int, offset: int, length: int)` | 766 | Ping payload bytes (0..125). |
| `func int ws_pong(handle: int, offset: int, length: int)` | 767 | Pong payload bytes (0..125). |
| `func int ws_recv(handle: int, offset: int, capacity: int, message_descriptor: int)` | 768 | Complete message payload count; fills metadata. |
| `func int ws_pending_len(handle: int)` | 769 | Retained message length, 0 if none. |
| `func int ws_close(handle: int, code: int, reason_offset: int, reason_length: int)` | 770 | 0, sends RFC 6455 close frame. |
| `func int ws_drop(handle: int)` | 771 | 0, releases listener or connection handle. |
| `func int ws_local_addr(handle: int, offset: int, capacity: int)` | 772 | Address byte count. |
| `func int ws_peer_addr(handle: int, offset: int, capacity: int)` | 773 | Connected peer address byte count. |
| `func int ws_read_timeout(handle: int, timeout_ms: int)` | 774 | 0, configures read deadline. |
| `func int ws_write_timeout(handle: int, timeout_ms: int)` | 775 | 0, configures write deadline. |
| `func int ws_flush(handle: int)` | 776 | 0, flushes queued control output. |
| `func int ws_status(handle: int)` | 777 | 0 open, 1 closing, 2 closed/unusable. |
| `func int ws_path(handle: int, offset: int, capacity: int)` | 778 | Request path and query byte count. |
| `func int ws_connect_url(scratch: int, url: &str, timeout_ms: int)` | 760 | Writes URL to caller scratch and connects. |
| `func int ws_send_string(handle: int, scratch: int, text: &str)` | 764 | Writes UTF-8 to scratch and sends text. |
| `func int ws_message_kind(descriptor: int)` | helper | Reads message kind. |
| `func int ws_message_close_code(descriptor: int)` | helper | Reads close code, 0 if absent. |

## Receive, messages and control

`ws_recv` delivers a whole message, including one reassembled from fragmented frames. The metadata output occupies 16 bytes: two little-endian i64 fields, kind at offset+0 and close code at offset+8. Metadata and payload ranges must not overlap. Kind 1 text; 2 binary; 3 ping; 4 pong; 5 close. Code is 0 except close with an explicit code. For close, payload contains the UTF-8 reason. Zero bytes is not EOF: an empty message/control is valid. Up to 1,048,560 message bytes (leaves space for the descriptor in the bank). Insufficient output capacity returns -6 and retains the message without touching payload/metadata. Inspect `ws_pending_len` and retry `ws_recv` with sufficient capacity. Oversized incoming protocol frames can make the connection unusable.

An incoming ping gets an automatic RFC 6455 pong; `ws_flush` sends pending control replies. Regularly receive/process frames: there is no background event loop for the program. Ping/pong payloads are limited to 125 bytes. `ws_close` accepts a valid RFC 6455 code and up to 123 UTF-8 reason bytes; code 0 means close without a code and requires an empty reason. After starting close, continue reading for the peer close and flush. `ws_drop` immediately releases the transport even without an orderly handshake; dropping a listener does not close already accepted connections.

## WSS and certificates

`ws://` and `wss://` URLs support OS DNS, IPv4 or IPv6. Embedded credentials and fragments are rejected. Redirects are not followed. WSS validates the chain, validity dates and server DNS/IP identity using WebPKI roots and ring. There is no skip-verification mode. `ws_connect_ca` adds one explicit DER CA (up to 64 KiB) to the public roots and accepts WSS only. Its 16-byte descriptor contains CA offset and DER size, both little-endian i64. `ws_connect` uses -1 for the absence of an additional descriptor.

`ws_listen_tls` accepts two 16-byte descriptors, each `[offset:i64, size:i64]`: chain and private key. Chain: repeated `[DER length:u32 little-endian, DER bytes]`, leaf first, up to 16 certificates of at most 64 KiB each. Key: DER PKCS#8/PKCS#1/SEC1 at most 64 KiB. Clear the bank region holding the key when no longer needed. The server does not require client certificates; this is not mTLS.

## Timeouts and failures

Connect/accept use a shared deadline for TCP, WSS and HTTP upgrade. DNS can block independently of that deadline. They accept 0 infinite or 1..86,400,000 ms. Connections start with 30-second read/write deadlines; change them with `ws_read_timeout` and `ws_write_timeout`. Each call's deadline applies to underlying TCP operations. Handshake input has an additional 1 MiB cap. Receive timeouts preserve partial state for another read. A send failure may have delivered part of the frame; its connection becomes unusable to prevent duplicate sends. Do not blindly retry the message.

| Code | Meaning |
| ---: | --- |
| -1 | Other I/O failure. |
| -2 | Invalid/closed handle or wrong handle type. |
| -3 | Invalid URL, UTF-8, close code, length, timeout, overlapping output, or descriptor content. |
| -4 | Operation deadline reached. |
| -6 | Output capacity or WebSocket size limit exceeded. |
| -7 | Connection refused. |
| -8 | Address unavailable/in use. |
| -9 | Connection closed or disconnected. |
| -10 | OS permission denied. |
| -11 | Handle/ID exhaustion. |
| -12 | TLS validation/protocol failure. |
| -13 | WebSocket handshake/protocol/HTTP upgrade failure. |

## Limits

No subprotocol negotiation, custom headers, application authentication/origin policy, compression extensions, proxy, HTTP/2/HTTP/3, mTLS, async control, adoption of an existing socket or native OS descriptors. The server accepts upgrades from clients that reach the listener; bind to loopback in tests and apply authentication/origin policy at the application or proxy layer before exposing a public listener.

## Managed API

These helpers accept strings or managed Buffer objects. Output is truncated to its actual length only after successful receive; preserve error status codes and check capacity before reuse.

`WsMessage { status: int, kind: int, close_code: int }`

- `int ws_open(url: &str, timeout_ms: int)`
- `int ws_listen_on(address: &str)`
- `int ws_open_ca(url: &str, timeout_ms: int, ca: Buffer)`
- `int ws_listen_secure(address: &str, chain: Buffer, private_key: Buffer)`
- `int ws_send_text_value(handle: int, value: &str)`
- `int ws_send_buffer(handle: int, data: Buffer)`
- `int ws_ping_buffer(handle: int, data: Buffer)`
- `int ws_pong_buffer(handle: int, data: Buffer)`
- `int ws_local_into(handle: int, data: Buffer)`
- `int ws_peer_into(handle: int, data: Buffer)`
- `int ws_path_into(handle: int, data: Buffer)`
- `int ws_close_with_reason(handle: int, code: int, reason: &str)`
- `WsMessage ws_receive_into(handle: int, data: Buffer)`
