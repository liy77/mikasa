# Native WebSocket (`@ws`)

[Português (Brasil)](../pt-br/native_services_ws.md)

[Native services](native-services.md) · [TCP](native_services_tcp.md) · [TLS](native_services_tls.md) · [HTTP](native_services_http.md)

`@ws` is Astra's RFC 6455 WebSocket library: client and server, UTF-8 text, binary messages, ping/pong, closing handshake, and WSS via rustls. It uses tungstenite for the handshake, client masking, frame validation and fragmented message reassembly. No subprocess, simulated protocol or transpilation fallback. The old implementation remains available as `@ws_legacy` and bare `ws`.

The same API is available in the VM, ownership-checked VM, optional JIT and broker-backed x86-64 AOT. AOT executes PE/ELF machine code; the broker owns sockets and TLS. This is not freestanding AOT support. This is unrestricted host network capability: only run trusted programs. Guarded mode does not grant this API.

## Event-driven connections and messages

`WebSocketServer.on("connection")` subscribes to successful handshakes. Drive I/O with `poll(timeout_ms)` (equivalent to `accept`); each accepted connection is independently owned. `WebSocket::from_event(event)` retrieves the existing accepted socket (alias, not a second connection).

```mika
import { WebSocketServer, WebSocket, EventSubscription, Event } from @ws
import { Buffer } from @buffer

func main() {
    server = WebSocketServer::listen("127.0.0.1:8080")
    connections = server.on("connection")
    peer = server.poll(10000)
    buffer = Buffer::alloc(0)
    connection = connections.receive_into(buffer)
    if connection.status >= 0 {
        socket = WebSocket::from_event(connection)
        messages = socket.on("message")
        frame = Buffer::alloc(4096)
        polled = socket.poll(frame,10000)
        data = Buffer::alloc(4096)
        received = messages.receive_into(data)
        if polled.status >= 0 && received.status >= 0 && received.code == 1 {
            println(data.to_string())
        }
        messages.close()
        frame.free()
        data.free()
    }
    peer.dispose()
    connections.close()
    server.close()
    buffer.free()
}
```

Both WebSocket classes expose `events()` (an instance-local EventEmitter), `on(name)`, `once(name)`, `off(subscription)`. `WebSocket.poll(Buffer,timeout_ms)` reads one frame with the configured timeout, just like `receive`, and publishes matching events into subscription queues. No hidden thread runs user code. Blocking I/O is driven by your program; use a finite timeout. Accept/receive still return the original results.

| Name | Payload | Source / code |
|---|---|---|
| connection | empty | accepted connection handle / 0 |
| message | text or binary | connection / 1 text, 2 binary |
| text, binary | frame bytes | connection / 0 |
| ping, pong | frame bytes | connection / 0 |
| close | received close reason | connection / WebSocket close code |
| dispose | empty | disposed listener/socket / 0 |
| error | empty | listener/socket / negative I/O error (not timeout/capacity) |

A wildcard subscription sees both the generic "message" and its specific "text"/"binary" event. Local `send` transmits frames; `socket.events().emit_text(...)` emits a local application notification only. The event emitter is detached on dispose/close of the underlying resource; pending subscriptions may be drained and closed afterward, and the emitter is reclaimed when the last is closed. A close frame alone does not dispose the socket. For more details and queue limits see [Events](native-events.md).


## Recommended API: WebSocketServer and WebSocket classes

`WebSocketServer` represents **one independent listener**; `WebSocket` represents **one accepted or client connection**. There is no global server. Create as many objects as needed within the 64 listener/connection handle limit per execution. The OS assigns ports requested as `:0`; `address()` returns the actual port. Objects expose negative constructor errors through `status()` without requiring raw bank offsets or OS handles.

```mika
import { WebSocketServer, WebSocket, WsMessage } from @ws
import { Buffer } from @buffer
```

Start with `WebSocketServer::listen` (or `listen_secure` for WSS). Check `valid()` before accepting. `accept(timeout_ms)` returns an independent `WebSocket`, even when other servers coexist. To initiate a client, use `WebSocket::connect(url, timeout_ms)` or `connect_ca` to add a trusted DER CA. Use `connect_with(url, timeout_ms, headers)` when the server requires headers such as `Origin`.

### Example server

```mika
import { WebSocketServer, WebSocket, WsMessage } from @ws
import { Buffer } from @buffer

func main() {
    server = WebSocketServer::listen("127.0.0.1:9876")
    if !server.valid() { println(server.status()) return }
    println(server.address())
    connection = server.accept(10000)
    if !connection.valid() { println(connection.status()) server.close() return }
    request = Buffer::alloc(128)
    message = connection.receive(request)
    if message.status >= 0 && message.kind == 1 {
        println(request.to_string())
        println(connection.send("hello"))
    }
    closing = Buffer::alloc(128)
    final_message = connection.receive(closing)
    println(final_message.kind == 5)
    flushed = connection.flush()
    request.free()
    closing.free()
    println(connection.dispose() == 0 && server.close() == 0)
}
```

### Example client

```mika
import { WebSocket, WsMessage } from @ws
import { Buffer } from @buffer

func main() {
    socket = WebSocket::connect("ws://127.0.0.1:9876/native", 5000)
    if !socket.valid() { println(socket.status()) return }
    socket.timeout(5000)
    println(socket.send("hi"))
    data = Buffer::alloc(128)
    message = socket.receive(data)
    if message.status >= 0 && message.kind == 1 {
        println(data.to_string())
    }
    closing = Buffer::alloc(128)
    println(socket.close(1000,"done") == 0)
    closed = socket.receive(closing)
    println(closed.kind == 5 && closed.close_code == 1000)
    data.free()
    closing.free()
    println(socket.dispose() == 0)
}
```

Save the files or use [ws_oop_server.mika](../../examples/native/ws_oop_server.mika) and [ws_oop_client.mika](../../examples/native/ws_oop_client.mika). Run the server in one terminal and the client in another. Both use loopback only.

```sh
astra run examples/native/ws_oop_server.mika
astra run examples/native/ws_oop_client.mika
```

Use `astra run --owned`, `astra jit` or `astra native-services` with the same files to select the other backends. JIT requires the `jit` feature; AOT uses the service broker.

### Multiple servers in one execution

```mika
import { WebSocketServer, WebSocket, WsMessage } from @ws
import { Buffer } from @buffer

func main() {
    first = WebSocketServer::listen("127.0.0.1:0")
    second = WebSocketServer::listen("127.0.0.1:0")
    if first.valid() && second.valid() {
        println(first.address())
        println(second.address())
        println(first.close() == 0 && second.valid())
    } else {
        println(first.status())
        println(second.status())
    }
    if first.valid() { first.close() }
    if second.valid() { second.close() }
    return
}
```

The two addresses are distinct, and closing the first does not affect the second. Accepted connections also remain alive after their listener closes. The [multi-server example](../../examples/native/ws_multi_server.mika) and `websocket_objects_multiple_listeners_and_peers_all_backends` test demonstrate two ephemeral listeners, two real peers, and a third peer accepted on the second listener after the first closes. Availability depends on addresses/ports and runtime resource limits, not a global variable.

### WebSocketServer methods

| Method | Result |
| --- | --- |
| `WebSocketServer::listen(address: &str) -> WebSocketServer` | Open a plain WS listener. |
| `WebSocketServer::listen_secure(address: &str, chain: Buffer, private_key: Buffer) -> WebSocketServer` | Open a WSS listener using DER chain and key. |
| `server.valid() -> bool` | True while listener exists. |
| `server.status() -> int` | 0 active or negative error (including failed bind/closed). |
| `server.address() -> str` | Actual bound host:port; empty on failure. |
| `server.address_into(output: Buffer) -> int` | Address byte count or negative error. |
| `server.accept(timeout_ms: int) -> WebSocket` | Independent handshaken connection object. |
| `server.close() -> int` | 0; closes only this listener. |

### WebSocket methods

| Method | Result |
| --- | --- |
| `WebSocket::connect(url: &str, timeout_ms: int) -> WebSocket` | Connect WS/WSS with public roots. |
| `WebSocket::connect_ca(url: &str, timeout_ms: int, ca: Buffer) -> WebSocket` | Connect WSS with an added DER CA. |
| `WebSocket::connect_with(url: &str, timeout_ms: int, headers: &str) -> WebSocket` | Connect with extra request headers, one `Name: value` per line (for example `Origin`). Handshake headers (`Host`, `Upgrade`, `Connection`, `Sec-WebSocket-*`) are refused with -3. |
| `connection.valid() -> bool` | True when handle exists and open/closing; false when unusable. |
| `connection.status() -> int` | 0 open, 1 closing, 2 unusable, negative failure. |
| `connection.send(text: &str) -> int` | UTF-8 payload byte count. |
| `connection.send_binary(data: Buffer) -> int` | Binary payload byte count. |
| `connection.receive(data: Buffer) -> WsMessage` | One complete message with status/kind/close_code. |
| `connection.pending_length() -> int` | Bytes in retained message, or 0 if none. |
| `connection.receive_part(buffer) -> int` | Moves the next part of a retained message (one that returned -6) into `buffer` and returns its length; 0 once the whole message is taken. Use it for messages larger than the 31 MiB Buffer pool. |
| `connection.ping(data: Buffer) -> int` | Ping payload byte count (≤125). |
| `connection.pong(data: Buffer) -> int` | Pong payload byte count (≤125). |
| `connection.ping_empty() / pong_empty() -> int` | 0 on successful empty control frame. |
| `connection.read_timeout(ms: int) -> int` | 0; configure read deadline. |
| `connection.write_timeout(ms: int) -> int` | 0; configure write deadline. |
| `connection.timeout(ms: int) -> int` | 0; configure both deadlines. |
| `connection.flush() -> int` | Flush queued control output. |
| `connection.address() -> str` | Actual local numeric address; empty on failure. |
| `connection.peer_address() -> str` | Actual peer address; empty on failure. |
| `connection.path() -> str` | HTTP upgrade path/query (up to 4096 bytes); empty on failure. |
| `connection.address_into(output: Buffer) / peer_address_into(output: Buffer) / path_into(output: Buffer) -> int` | Byte count or negative error. |
| `connection.close(code: int, reason: &str) -> int` | Start RFC 6455 closing handshake (0 on success). |
| `connection.dispose() -> int` | 0; immediately releases this connection. |

Each `.receive(buffer)` returns `WsMessage { status: int, kind: int, close_code: int }`. Status is the byte count on success or a negative error; `kind` uses 1 text, 2 binary, 3 ping, 4 pong, 5 close. Receive shrinks the Buffer to the received size **only on success**. Allocate another Buffer if the next message may be larger. On -6 the message is retained and the Buffer stays unchanged; `pending_length()` gives the required capacity. Zero bytes is a valid message. An incoming message may have up to 32 MiB; a larger one ends the connection.

Address/path methods returning `str` return an empty string on failure; use the `Into` variants for error codes, then `output.truncate(n)` using successful size `n`. `close(code,reason)` initiates the handshake; keep reading the peer close and `flush()`. `dispose()` actually releases the connection without waiting for a handshake. Each object wraps a handle; copying it does not duplicate the socket. Closing or disposing an alias invalidates its aliases, but not other servers or connections. Release is explicit, not an RAII destructor.

`listen_secure` takes a DER chain encoded as repeated `[u32 little-endian length, DER bytes]` (leaf first) and the DER private key in separate Buffers. `connect_ca` takes an additional DER CA and verifies chain, validity dates and DNS/IP identity; it does not disable verification. See WSS and certificates below for details.

## Functional and low-level API (compatibility)

All previous functions remain available. The managed helpers `ws_open`, `ws_listen_on`, `ws_send_text_value`, `ws_receive_into` and other Buffer wrappers remain compatible; the explicit-offset functions below are useful for low-level code.

## Legacy raw-offset fixtures (compatibility tests)

For new programs, use `ws_oop_server.mika` and `ws_oop_client.mika` above. The older [ws_server.mika](../../examples/native/ws_server.mika) and [ws_client.mika](../../examples/native/ws_client.mika) files remain solely as raw-offset compatibility fixtures, not the recommended approach.

## Byte bank and handles

Each execution owns a bounds-checked 1,048,576-byte bank. Offsets, lengths, capacities and handles are i64. Use `@buffer` for bytes and text; UTF-8 has no NUL terminator. Positive handles are library-local, opaque, and never reused. Up to 64 listeners/connections are simultaneously open. Helpers accepting `&str` write to a caller-supplied scratch offset rather than a hidden range. Check all results before using lengths or handles. Invalid bank ranges trap.

## Complete API

| Signature | Op | Successful return |
| --- | ---: | --- |
| `func int ws_connect(url: int, length: int, timeout_ms: int)` | 760 | Positive connected handle; bundled trust roots for WSS. |
| `func int ws_connect_ca(url: int, length: int, timeout_ms: int, ca_descriptor: int)` | 760 | Positive connected WSS handle; add one explicitly trusted DER CA. |
| (op 779) `url, length, timeout_ms, headers_descriptor` | 779 | Positive connected handle; the descriptor points at UTF-8 `Name: value` lines added to the handshake request. |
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
- `int ws_open_headers(url: &str, timeout_ms: int, headers: &str)`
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
