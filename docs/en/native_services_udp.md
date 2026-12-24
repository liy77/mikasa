# UDP library: complete guide

[Português (Brasil)](../pt-br/native_services_udp.md)

[Native services](native-services.md) · [TCP/UDP ABI](native_services_net.md) · [TCP](native_services_tcp.md)

The **UDP** library uses real operating-system sockets on Windows and Linux, through Astra's shared service. Use `import { ... } from @udp` (alias of `@net`). The functions live in `std/native_net.mika`. Every parameter and result is `int` (64 bits). No Rust transpilation fallback or socket simulation is involved.

Works in the interpreter, ownership-checked VM, optional JIT, and x86-64 service-backed AOT. AOT executes PE/ELF machine code while the broker owns OS resources. It is not the freestanding executable mode. Run trusted programs only: networking is an unrestricted capability, not a guarded-mode grant.

## Object-oriented API (recommended)

Every `UdpSocket::bind(address)` creates its own real socket. The managed data/address Buffers do not require manual descriptors or offsets.

```mika
import { UdpSocket } from @udp
import { Buffer } from @buffer

func main() {
    sender = UdpSocket::bind("127.0.0.1:0")
    receiver = UdpSocket::bind("127.0.0.1:0")
    if sender.valid() && receiver.valid() {
        println(receiver.readTimeout(3000))
        data = Buffer::from("hello")
        output = Buffer::alloc(64)
        address = Buffer::alloc(128)
        println(sender.sendTo(data, receiver.address()))
        n = receiver.receiveFrom(output,address)
        if n >= 0 {
            output.truncate(n)
            println(output.toString())
            println(address.toString())
        }
        address.free()
        output.free()
        data.free()
    }
    println(sender.close())
    println(receiver.close())
}
```

- `connect(address)`, `send(Buffer)`, `sendText(text)`, `receiveInto(Buffer)`, `sendTo(Buffer,address)`, `receiveFrom(Buffer,addressBuffer)`, `peek(Buffer)`. On success `receiveFrom` truncates the sender address Buffer to the actual address length; allocate a fresh capacity before another receive. The data Buffer is not truncated automatically.
- `address()`, `peerAddress()`, `addressInto(Buffer)`, `peerAddressInto(Buffer)`, timeouts and TTL: see [TCP](native_services_tcp.md).
- `broadcast(0/1)`, `getBroadcast()`, `joinMulticastV4(group,interface)`, `leaveMulticastV4(group,interface)`, `joinMulticastV6(group,interface)`, `leaveMulticastV6(group,interface)`, `multicastLoopV4(0/1)`, `multicastLoopV6(0/1)`, `getMulticastLoopV4()`, `getMulticastLoopV6()`, `multicastTtlV4(value)`, `getMulticastTtlV4()`, `nonblocking(0/1)`, `takeError()`.
- `status()` returns 0 or negative error; `valid()` checks liveness. `close()` invalidates copies of the same handle. `duplicate()` creates a separate handle to the same OS endpoint. Release explicitly, and free caller-owned Buffers separately.

The low-level functions below remain available.


## Binary bank and addresses

Use `@buffer`: 1,048,576-byte bank, offsets and lengths in bytes, UTF-8 text without NUL. Addresses include `127.0.0.1:9000`, `[::1]:9000`, or `localhost:9000`; the OS resolves DNS. Binding to port 0 lets the OS choose a port. Positive handles are opaque, library/ execution-local, never reused (1,024 open socket limit). Check negative results before using lengths/handles. Invalid bank ranges trap instead of returning an ordinary I/O error.

## Library-specific API

All signatures return `int`. Negative results follow the error table.

| Signature | Successful return |
| --- | --- |
| `func int udp_bind(address: int, length: int)` | Positive bound UDP handle. |
| `func int udp_connect(handle: int, address: int, length: int)` | 0; sets default destination and filters incoming peers. |
| `func int udp_send(handle: int, offset: int, length: int)` | Datagram bytes sent to connected peer. |
| `func int udp_recv(handle: int, offset: int, capacity: int)` | Datagram byte count; sender discarded. |
| `func int udp_send_to(handle: int, offset: int, length: int, descriptor: int)` | Datagram bytes sent to descriptor destination. |
| `func int udp_recv_from(handle: int, offset: int, capacity: int, descriptor: int)` | Datagram bytes; writes sender address to descriptor output. |
| `func int udp_peek(handle: int, offset: int, capacity: int)` | Datagram bytes without consuming it. |
| `func int udp_set_broadcast(handle: int, enabled: int)` | 0; enable/disable IPv4 broadcast (0/1). |
| `func int udp_broadcast(handle: int)` | 0/1 broadcast setting. |
| `func int udp_join_multicast_v4(handle: int, group: int, interface: int)` | 0; join IPv4 multicast group/interface. |
| `func int udp_leave_multicast_v4(handle: int, group: int, interface: int)` | 0; leave IPv4 multicast group/interface. |
| `func int udp_join_multicast_v6(handle: int, group: int, length: int, interface: int)` | 0; join group literal in bank using OS interface index. |
| `func int udp_leave_multicast_v6(handle: int, group: int, length: int, interface: int)` | 0; leave group literal in bank using OS interface index. |
| `func int udp_set_multicast_loop_v4(handle: int, enabled: int)` | 0; configure IPv4 multicast loopback (0/1). |
| `func int udp_multicast_loop_v4(handle: int)` | 0/1 IPv4 multicast loopback. |
| `func int udp_set_multicast_loop_v6(handle: int, enabled: int)` | 0; configure IPv6 multicast loopback (0/1). |
| `func int udp_multicast_loop_v6(handle: int)` | 0/1 IPv6 multicast loopback. |
| `func int udp_set_multicast_ttl_v4(handle: int, ttl: int)` | 0; IPv4 multicast hop limit, 0..255. |
| `func int udp_multicast_ttl_v4(handle: int)` | IPv4 multicast TTL. |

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

UDP preserves datagram boundaries but does not guarantee delivery, order or uniqueness. `udp_connect` sets a default peer, not a handshake; `udp_send` requires a connected destination. `udp_recv` also works on an unconnected bound socket, ignoring the sender. Zero is a valid empty datagram, not EOF. An internal 65,535-byte buffer prevents silent truncation. Insufficient capacity returns -6 and leaves the data/address/descriptor unchanged. Receive consumes the datagram; `udp_peek` does not.

Timeouts: 0 infinite, or 1..86,400,000 ms. TCP connect shares the budget across resolved addresses (DNS can block separately). Accept waits using polling with a sleep of up to 2 ms. Read/write timeout is per underlying OS I/O, not a total deadline for read_exact/write_all. Nonblocking mode takes precedence over timeouts and returns -5 on would-block; -4 indicates timeout. Cloned aliases share the endpoint and options; closing one does not close the others.

## Datagram address descriptor

The `udp_send_to`/ `udp_recv_from` descriptor occupies 16 bytes: two little-endian i64 fields, address offset followed by length/capacity. Send uses the destination UTF-8 length. Receive provides capacity and replaces it with the actual source address length on success. Reset capacity before reusing the descriptor. Data, address and descriptor ranges must not overlap. Use `buffer_write_i64` and `buffer_read_i64`, not pointers.

## IPv4/IPv6 multicast

IPv4 group and interface numbers are u32 in natural network order: 239.255.0.1 = 4026466305, 127.0.0.1 = 2130706433; interface 0 allows OS selection. For IPv6, write an unbracketed literal (e.g. `ff02::114`) to the bank and pass its offset, length and the OS interface index (0 selects default). The group must be multicast. Binding, membership and options depend on address family and interface. The example only joins and leaves a local group; it transmits no packets.

```mika
import { buffer_write_text } from @buffer
import { udp_bind, udp_join_multicast_v4, udp_leave_multicast_v4, udp_set_multicast_loop_v4, udp_set_multicast_ttl_v4, socket_close } from @udp

func main() {
    n = buffer_write_text(0,"0.0.0.0:0")
    socket = udp_bind(0,n)
    if socket <= 0 { println(socket) return }
    println(udp_set_multicast_loop_v4(socket,1))
    println(udp_set_multicast_ttl_v4(socket,1))
    joined = udp_join_multicast_v4(socket,4026466305,2130706433)
    println(joined)
    if joined == 0 { println(udp_leave_multicast_v4(socket,4026466305,2130706433)) }
    socket_close(socket)
    return
}
```

## Runnable loopback example

Save as `udp_example.mika`. The example uses two loopback sockets and an OS-assigned port; it does not contact external services. Both checks print `true` on success.

```mika
import { buffer_write_text, buffer_set, buffer_get, buffer_write_i64, buffer_read_i64 } from @buffer
import { udp_bind, local_addr, udp_send_to, udp_recv_from, read_timeout, socket_close } from @udp

func main() {
    n = buffer_write_text(0,"127.0.0.1:0")
    sender = udp_bind(0,n)
    receiver = udp_bind(0,n)
    if sender <= 0 || receiver <= 0 {
        if sender > 0 { socket_close(sender) }
        if receiver > 0 { socket_close(receiver) }
        println(false)
        return
    }
    address_len = local_addr(receiver,100,64)
    if address_len > 0 {
        read_timeout(receiver,1000)
        buffer_write_i64(200,100)
        buffer_write_i64(208,address_len)
        buffer_set(300,0)
        buffer_set(301,255)
        buffer_set(302,128)
        sent = udp_send_to(sender,300,3,200)
        buffer_write_i64(400,500)
        buffer_write_i64(408,64)
        received = udp_recv_from(receiver,600,16,400)
        source_len = buffer_read_i64(408)
        println(sent == 3 && received == 3 && source_len > 0)
        println(buffer_get(600) == 0 && buffer_get(601) == 255 && buffer_get(602) == 128)
    }
    socket_close(sender)
    socket_close(receiver)
    return
}
```

## Run on each backend

```sh
astra run udp_example.mika
astra run --owned udp_example.mika
astra jit udp_example.mika
astra native-services udp_example.mika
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

UDP is not QUIC: it has no reliability, encryption or streams. Use [QUIC](native_services_quic.md) for those. No raw sockets, async event loop, arbitrary OS socket options or custom DNS resolver. The OS controls ports, routing and permissions.

[Low-level ABI contract, operations 100..142](native_services_net.md).

## Using Buffer

See the string and managed Buffer helpers in [@net](native_services_net.md), avoiding manual offsets.
