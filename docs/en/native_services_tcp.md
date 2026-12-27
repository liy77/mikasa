# TCP library: complete guide

[Português (Brasil)](../pt-br/native_services_tcp.md)

[Native services](native-services.md) · [TCP/UDP ABI](native_services_net.md) · [UDP](native_services_udp.md)

The **TCP** library uses real operating-system sockets on Windows and Linux, through Astra's shared service. Use `import { ... } from @tcp` (alias of `@net`). The functions live in `std/native_net.mika`. Every parameter and result is `int` (64 bits). No Rust transpilation fallback or socket simulation is involved.

Works in the interpreter, ownership-checked VM, optional JIT, and x86-64 service-backed AOT. AOT executes PE/ELF machine code while the broker owns OS resources. It is not the freestanding executable mode. Run trusted programs only: networking is an unrestricted capability, not a guarded-mode grant.

## Object-oriented API (recommended)

Use classes instead of raw handles. Each `TcpServer::listen` creates a distinct listener; closing one never closes another or its accepted sockets.

```mika
import { TcpServer, TcpSocket } from @tcp
import { Buffer } from @buffer

func main() {
    first = TcpServer::listen("127.0.0.1:0")
    second = TcpServer::listen("127.0.0.1:0")
    if first.valid() && second.valid() {
        client = TcpSocket::connect(second.address(),3000)
        peer = second.accept(3000)
        println(first.close())
        if client.valid() && peer.valid() {
            println(client.write_text("hello"))
            data = Buffer::alloc(5)
            println(peer.read_exact_into(data))
            println(data.to_string())
            data.free()
        }
        println(client.close())
        println(peer.close())
    }
    println(second.close())
}
```

- `TcpServer::listen(address)`, `accept(timeout_ms)`, `address()`, `address_into(Buffer)`, `nonblocking(0/1)`, `ttl()`, `set_ttl(value)`.
- `TcpSocket::connect(address, timeout_ms)`, `read_into(Buffer)`, `read_exact_into(Buffer)`, `write(Buffer)`, `write_all(Buffer)`, `write_text(text)`, `peek(Buffer)`, `shutdown(mode)`.
- Socket addresses: `address()`, `peer_address()` (empty string on error), `address_into(Buffer)`, `peer_address_into(Buffer)` (byte count or negative status).
- Options: `read_timeout(ms)`, `write_timeout(ms)`, `get_read_timeout()`, `get_write_timeout()`, `no_delay(0/1)`, `get_no_delay()`, `nonblocking(0/1)`, `ttl()`, `set_ttl(value)`, `take_error()`.
- Both classes: `valid()` tests the live resource, `status()` returns 0 or a negative status, `close()` releases the handle. Assignment copies the same handle; closing it invalidates its copies. `duplicate()` creates a new independently closable handle **for the same** OS socket, not a new listener. Ownership is explicit; no automatic destructor. Buffers remain caller-owned.

The low-level functions below are still supported.


## Binary bank and addresses

Use `@buffer`: 1,048,576-byte bank, offsets and lengths in bytes, UTF-8 text without NUL. Addresses include `127.0.0.1:9000`, `[::1]:9000`, or `localhost:9000`; the OS resolves DNS. Binding to port 0 lets the OS choose a port. Positive handles are opaque, library/ execution-local, never reused (1,024 open socket limit). Check negative results before using lengths/handles. Invalid bank ranges trap instead of returning an ordinary I/O error.

## Library-specific API

All signatures return `int`. Negative results follow the error table.

| Signature | Successful return |
| --- | --- |
| `func int tcp_connect(address: int, length: int, timeout_ms: int)` | Positive connected handle; -n error. |
| `func int tcp_listen(address: int, length: int)` | Positive listener handle (bind + listen). |
| `func int tcp_accept(listener: int, timeout_ms: int)` | Positive connected handle; waits for a client. |
| `func int tcp_read(handle: int, offset: int, length: int)` | Bytes read, possibly partial; 0 EOF or empty request. |
| `func int tcp_write(handle: int, offset: int, length: int)` | Bytes written, possibly partial. |
| `func int tcp_read_exact(handle: int, offset: int, length: int)` | Requested length on success; blocking only. |
| `func int tcp_write_all(handle: int, offset: int, length: int)` | Requested length on success; blocking only. |
| `func int tcp_peek(handle: int, offset: int, capacity: int)` | Available bytes without consuming input. |
| `func int tcp_shutdown(handle: int, mode: int)` | 0; mode 0 read, 1 write, 2 both. |
| `func int tcp_set_nodelay(handle: int, enabled: int)` | 0; set TCP_NODELAY (0/1). |
| `func int tcp_nodelay(handle: int)` | 0/1; read TCP_NODELAY. |

## Shared socket API

| Signature | Successful return |
| --- | --- |
| `func int socket_close(handle: int)` | 0; releases one handle. |
| `func int socket_clone(handle: int)` | New positive alias handle; shares endpoint/options. |
| `func int local_addr(handle: int, offset: int, capacity: int)` | UTF-8 local address byte count. |
| `func int peer_addr(handle: int, offset: int, capacity: int)` | UTF-8 peer address byte count; connected socket only. |
| `func int read_timeout(handle: int, timeout_ms: int)` | 0; set read timeout (0 infinite). |
| `func int write_timeout(handle: int, timeout_ms: int)` | 0; set write timeout (0 infinite). |
| `func int socket_read_timeout(handle: int)` | Configured read timeout in ms, 0 infinite. |
| `func int socket_write_timeout(handle: int)` | Configured write timeout in ms, 0 infinite. |
| `func int socket_set_ttl(handle: int, ttl: int)` | 0; configure IP TTL 1..255. |
| `func int socket_ttl(handle: int)` | IP TTL. |
| `func int socket_nonblocking(handle: int, enabled: int)` | 0; configure nonblocking mode (0/1). |
| `func int socket_take_error(handle: int)` | 0 if no pending error; otherwise negative mapped OS error. |
| `func int resolve(address: int, length: int, offset: int, capacity: int)` | Byte count of newline-separated numeric host:port addresses. |

## Behavior and timeouts

TCP is an ordered byte stream without message boundaries. `tcp_read` and `tcp_write` can transfer fewer bytes than requested. A zero read means EOF (or an empty request). `tcp_read_exact` and `tcp_write_all` are blocking-only and return the requested length on success. On failure, some bytes may already have been consumed or written; progress is unspecified. Do not blindly retry. Use partial operations for explicit progress. Cloning creates another handle to the same socket, not a new connection; `tcp_shutdown` affects the entire connection.

Timeouts: 0 infinite, or 1..86,400,000 ms. TCP connect shares the budget across resolved addresses (DNS can block separately). Accept waits using polling with a sleep of up to 2 ms. Read/write timeout is per underlying OS I/O, not a total deadline for read_exact/write_all. Nonblocking mode takes precedence over timeouts and returns -5 on would-block; -4 indicates timeout. Cloned aliases share the endpoint and options; closing one does not close the others.

## Runnable loopback example with TcpServer, TcpSocket and Buffer

One process binds a loopback listener on an ephemeral port, connects a client, accepts a peer, duplicates the socket and exchanges binary bytes using `Buffer::from_bytes` and `Buffer::alloc`.

```mika
import { TcpServer, TcpSocket } from @tcp
import { Buffer } from @buffer

func main() {
    listener = TcpServer::listen("127.0.0.1:0")
    if !listener.valid() { println(listener.status()) return }
    client = TcpSocket::connect(listener.address(),1000)
    if !client.valid() { println(client.status()); listener.close(); return }
    server = listener.accept(1000)
    if !server.valid() { println(server.status()); client.close(); listener.close(); return }
    server.read_timeout(1000)
    client.write_timeout(1000)

    payload = Buffer::from_bytes([0,255,128])
    received = Buffer::alloc(payload.length())
    alias = client.duplicate()
    if alias.valid() {
        sent = alias.write_all(payload)
        copied = server.read_exact_into(received)
        println(sent == 3 && copied == 3 && received.get(1) == 255)
        alias.close()
    }
    println(client.shutdown(1) == 0 && server.read_into(received) == 0)
    payload.free()
    received.free()
    server.close()
    client.close()
    listener.close()
    return
}
```

Runnable file: [tcp_buffer_loopback.mika](../../examples/native/tcp_buffer_loopback.mika). Both checks print `true`.

## Run on each backend

```sh
astra run examples/native/tcp_buffer_loopback.mika
astra run --owned examples/native/tcp_buffer_loopback.mika
astra jit examples/native/tcp_buffer_loopback.mika
astra native-services examples/native/tcp_buffer_loopback.mika
```

JIT requires the `jit` build feature. The last command compiles and runs native machine code with the broker.

## Errors

| Code | Meaning |
| --- | --- |
| -1 | Other OS or resolver error. |
| -2 | Unknown/closed handle or inappropriate socket type. |
| -3 | Invalid input (timeout, boolean, address, overlap). |
| -4 | Timeout. |
| -5 | Would block in nonblocking mode. |
| -6 | Output or datagram capacity too small. |
| -7 | Connection refused. |
| -8 | Address unavailable or in use. |
| -9 | Connection closed/reset/not connected, broken pipe or premature exact-read EOF. |
| -10 | OS permission denied. |
| -11 | Handle table limit or ID exhaustion. |

## Limits and related libraries

No built-in TLS, async event loop, native descriptors, Unix-domain socket or arbitrary OS socket options in TCP. For encrypted connections see [TLS](native_services_tls.md); for requests, [HTTP](native_services_http.md); for MQTT protocol, [MQTT](native_services_mqtt.md).

[Low-level ABI contract, operations 100..142](native_services_net.md).

## Using Buffer

See the string and managed Buffer helpers in [@net](native_services_net.md), avoiding manual offsets.
