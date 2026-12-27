# Shared native-services network ABI (TCP and UDP)

**Library guides:** [TCP](native_services_tcp.md) · [UDP](native_services_udp.md) · [Shared native services](native-services.md).

[Português (Brasil)](../pt-br/native_services_net.md)

This is the low-level network service contract used by the common runtime, not
a claim that the legacy self-contained Astra machine-code socket intrinsics
support it. The public wrappers are in std/native_net.mika; imports may use the tcp and udp aliases. The calling backend must implement the service/bank ABI and apply
its network capability checks before invoking these operations.

The socket table is owned by a single runtime instance, with a maximum of
1,024 open sockets. Each successful create/accept returns a positive opaque
handle. Handle IDs are strictly increasing and never reused, even after close.
The OS resource is dropped when the last alias is closed or the runtime is destroyed. The caller never
gets an OS file descriptor or pointer.

All offsets and lengths are signed 64-bit values validated against the byte
bank before an operation can access memory. Invalid bank ranges trap, rather
than becoming ordinary I/O errors. Addresses are UTF-8 host:port strings
without NUL, whitespace or delimiters other than address syntax. IPv6
literals use brackets, e.g. [::1]:9000. Hostnames use the OS DNS resolver.
Numeric addresses returned by the runtime use the standard SocketAddr format.
Unspecified local addresses and port 0 are accepted on bind (OS chooses port).
Input addresses are limited to 1,024 bytes. Binary data is arbitrary bytes.
No string terminator is copied. Length and handle results are signed i64.

## Operation table

Each call takes op and four i64 arguments in this order. Unused arguments are
zero. Negative result means failure. Address output copies nothing when the
capacity is insufficient.

| Op | Name | Arguments a,b,c,d | Successful result |
|---:|---|---|---|
| 100 | TCP connect | addr offset, addr len, timeout ms, 0 | TCP handle |
| 101 | TCP listen | addr offset, addr len, 0, 0 | listener handle |
| 102 | TCP accept | listener, timeout ms, 0, 0 | connected TCP handle |
| 103 | TCP read | handle, data offset, max len, 0 | bytes, 0 EOF/empty request |
| 104 | TCP write | handle, data offset, len, 0 | bytes written |
| 105 | TCP shutdown | handle, 0 read / 1 write / 2 both, 0, 0 | 0 |
| 106 | Socket close | handle, 0, 0, 0 | 0 |
| 107 | Local address | handle, out offset, capacity, 0 | address byte count |
| 108 | Peer address | TCP/connected UDP handle, out offset, capacity, 0 | address byte count |
| 109 | Read timeout | TCP/UDP handle, timeout ms, 0, 0 | 0 |
| 110 | Write timeout | TCP/UDP handle, timeout ms, 0, 0 | 0 |
| 111 | Set TCP_NODELAY | TCP handle, 0 false / 1 true, 0, 0 | 0 |
| 112 | UDP bind | addr offset, addr len, 0, 0 | UDP handle |
| 113 | UDP connect | UDP handle, addr offset, addr len, 0 | 0 |
| 114 | UDP send | UDP handle, data offset, len, 0 | datagram bytes sent |
| 115 | UDP receive | UDP handle, data offset, capacity, 0 | datagram bytes |
| 116 | UDP send_to | UDP handle, data offset, len, descriptor offset | datagram bytes sent |
| 117 | UDP recv_from | UDP handle, data offset, capacity, descriptor offset | datagram bytes |
| 118 | Set UDP broadcast | UDP handle, 0 false / 1 true, 0, 0 | 0 |
| 119 | Set IP TTL | handle, 1..255, 0, 0 | 0 |
| 120 | TCP peek | handle, data offset, max len, 0 | bytes |
| 121 | UDP peek | handle, data offset, capacity, 0 | datagram bytes |
| 122 | Nonblocking | TCP/UDP/listener handle, 0 false / 1 true, 0, 0 | 0 |
| 123 | Resolve DNS/numeric | input addr offset, len, output offset, cap | newline-delimited numeric address bytes |
| 124 | Get IP TTL | handle, 0, 0, 0 | TTL |
| 125 | Get TCP_NODELAY | TCP handle, 0, 0, 0 | 0/1 |
| 126 | Get UDP broadcast | UDP handle, 0, 0, 0 | 0/1 |
| 127 | Clone socket | handle, 0, 0, 0 | new alias handle |
| 128 | TCP write_all | TCP handle, data offset, len, 0 | len |
| 129 | TCP read_exact | TCP handle, data offset, len, 0 | len |
| 130 | Take pending socket error | handle, 0, 0, 0 | 0 (no pending error) or mapped negative error |
| 131 | Join IPv4 multicast | UDP handle, group IPv4 u32, interface IPv4 u32, 0 | 0 |
| 132 | Leave IPv4 multicast | UDP handle, group IPv4 u32, interface IPv4 u32, 0 | 0 |
| 133 | Join IPv6 multicast | UDP handle, group UTF-8 offset, len, interface index u32 | 0 |
| 134 | Leave IPv6 multicast | UDP handle, group UTF-8 offset, len, interface index u32 | 0 |
| 135 | Set IPv4 multicast loop | UDP handle, 0/1, 0, 0 | 0 |
| 136 | Get IPv4 multicast loop | UDP handle, 0, 0, 0 | 0/1 |
| 137 | Set IPv6 multicast loop | UDP handle, 0/1, 0, 0 | 0 |
| 138 | Get IPv6 multicast loop | UDP handle, 0, 0, 0 | 0/1 |
| 139 | Set IPv4 multicast TTL | UDP handle, 0..255, 0, 0 | 0 |
| 140 | Get IPv4 multicast TTL | UDP handle, 0, 0, 0 | TTL |
| 141 | Get read timeout | TCP/UDP handle,0,0,0 | milliseconds, 0 for infinite |
| 142 | Get write timeout | TCP/UDP handle,0,0,0 | milliseconds, 0 for infinite |

UDP send_to/recv_from descriptor: exactly sixteen bytes in the bank, holding
two little-endian i64 fields: address buffer offset and length/capacity.
For send_to, the second field is the input text length. For recv_from, the
second field is address output capacity and is replaced with the actual
address byte count on success. Descriptor, address and data ranges must not
overlap. The caller must reset capacity before the next recv_from.

Op 127 duplicates a real OS socket. Aliases have independent lifetimes and
share the underlying endpoint and socket state, including timeout and
nonblocking settings. Closing one does not close the others. A shutdown
affects the connection, not just the alias.

Ops 128/129 use the standard blocking write_all/read_exact loops and return
the requested length on success. They reject nonblocking mode. Timeouts are
per underlying OS I/O operation, not an aggregate deadline; a progressing
peer may keep an operation active for longer than the configured timeout.
On negative return, partial data may already have been sent or read into
the destination buffer; the count is unspecified, so do not blindly retry
the same range. Early EOF for read_exact returns -9. Prefer the partial
read/write calls for precise progress reporting.

IPv4 multicast group/interface numbers use the natural big-endian numeric
IPv4 address (e.g. 127.0.0.1 = 2130706433); interface 0 lets the OS select.
IPv6 group is an unbracketed IPv6 literal and the separate interface index
is an OS interface index (0 selects the default). The group must be a
multicast address. Bind and connected peer use the existing UDP operations;
multicast routing, delivery, membership and option availability depend on
the OS/network interface. No packet transmission is required to join/leave.

A TCP stream read/write can transfer fewer bytes than requested: callers must
loop to implement read_exact/write_all. UDP is message-oriented. A 65,535-byte
internal scratch buffer prevents silent truncation. A datagram larger than the
caller capacity returns -6 and leaves data/address/descriptor untouched; the
datagram has been consumed by receive, but not by peek. Zero length is a
legitimate UDP datagram, not EOF. UDP receive/peek can also operate on
unconnected bound sockets, discarding the sender address.

Timeouts accept 0 for infinite (clear a configured timeout) or 1..86,400,000
milliseconds. Connect attempts share the elapsed-time budget across resolved
addresses. OS DNS can itself block independently of that timeout. Nonblocking
mode takes precedence over configured timeouts. Listener accept is implemented
using nonblocking OS accept and a bounded 2 ms sleep loop when waiting; accepted
streams start in blocking mode. Socket options may be subject to OS and address
family support.

## Error codes

| Result | Meaning |
|---:|---|
| -1 | Other OS or resolver error |
| -2 | Unknown/closed handle or inappropriate socket type |
| -3 | Invalid input (including timeout, boolean, address, overlap) |
| -4 | Timeout |
| -5 | Would block (nonblocking socket) |
| -6 | Output or datagram capacity too small |
| -7 | Connection refused |
| -8 | Address unavailable or in use |
| -9 | Connection closed/reset/not connected or broken pipe |
| -10 | OS permission denied |
| -11 | Handle table limit or ID exhaustion |

No TLS, custom DNS server, asynchronous event loop, QUIC, MQTT,
raw socket protocol, Unix-domain sockets, arbitrary native descriptors, or
caller-defined OS socket options are implemented by this TCP/UDP module.
[MQTT](native_services_mqtt.md), [QUIC](native_services_quic.md), [TLS](native_services_tls.md) and [HTTP](native_services_http.md) require separate protocol services. Network security and
permissions are properties of the calling backend, not this byte-bank API.

The runtime unit tests use only localhost: IPv4 and IPv6 (where available),
multiple simultaneous handles, bind/listen/accept, connected and unconnected
UDP, DNS localhost, binary data, truncation, shutdown, errors and both timeout
and nonblocking behavior, cloned aliases and multicast membership on local interfaces. They do not contact external services.

See [TCP](native_services_tcp.md) and [UDP](native_services_udp.md) for public signatures and runnable examples.

## Public signatures

The separate [TCP](native_services_tcp.md) and [UDP](native_services_udp.md) guides provide examples and return semantics by protocol.

- `func int tcp_connect(address: int, length: int, timeout_ms: int)`
- `func int tcp_listen(address: int, length: int)`
- `func int tcp_accept(listener: int, timeout_ms: int)`
- `func int tcp_read(handle: int, offset: int, length: int)`
- `func int tcp_write(handle: int, offset: int, length: int)`
- `func int tcp_shutdown(handle: int, mode: int)`
- `func int socket_close(handle: int)`
- `func int local_addr(handle: int, offset: int, capacity: int)`
- `func int peer_addr(handle: int, offset: int, capacity: int)`
- `func int read_timeout(handle: int, timeout_ms: int)`
- `func int write_timeout(handle: int, timeout_ms: int)`
- `func int tcp_set_nodelay(handle: int, enabled: int)`
- `func int udp_bind(address: int, length: int)`
- `func int udp_connect(handle: int, address: int, length: int)`
- `func int udp_send(handle: int, offset: int, length: int)`
- `func int udp_recv(handle: int, offset: int, capacity: int)`
- `func int udp_send_to(handle: int, offset: int, length: int, descriptor: int)`
- `func int udp_recv_from(handle: int, offset: int, capacity: int, descriptor: int)`
- `func int udp_set_broadcast(handle: int, enabled: int)`
- `func int socket_set_ttl(handle: int, ttl: int)`
- `func int tcp_peek(handle: int, offset: int, capacity: int)`
- `func int udp_peek(handle: int, offset: int, capacity: int)`
- `func int socket_nonblocking(handle: int, enabled: int)`
- `func int resolve(address: int, length: int, offset: int, capacity: int)`
- `func int socket_ttl(handle: int)`
- `func int tcp_nodelay(handle: int)`
- `func int udp_broadcast(handle: int)`
- `func int socket_clone(handle: int)`
- `func int tcp_write_all(handle: int, offset: int, length: int)`
- `func int tcp_read_exact(handle: int, offset: int, length: int)`
- `func int socket_take_error(handle: int)`
- `func int udp_join_multicast_v4(handle: int, group: int, interface: int)`
- `func int udp_leave_multicast_v4(handle: int, group: int, interface: int)`
- `func int udp_join_multicast_v6(handle: int, group: int, length: int, interface: int)`
- `func int udp_leave_multicast_v6(handle: int, group: int, length: int, interface: int)`
- `func int udp_set_multicast_loop_v4(handle: int, enabled: int)`
- `func int udp_multicast_loop_v4(handle: int)`
- `func int udp_set_multicast_loop_v6(handle: int, enabled: int)`
- `func int udp_multicast_loop_v6(handle: int)`
- `func int udp_set_multicast_ttl_v4(handle: int, ttl: int)`
- `func int udp_multicast_ttl_v4(handle: int)`
- `func int socket_read_timeout(handle: int)`
- `func int socket_write_timeout(handle: int)`

## Managed procedural helpers (compatibility)

These helpers use text or managed objects from [@buffer](native_services_buffer.md), without manually choosing global offsets. Handles and status codes follow the same low-level contract.

- `tcp_connect_to(address: &str, timeout_ms: int) -> int`
- `tcp_listen_on(address: &str) -> int`
- `tcp_read_into(handle: int, data: Buffer) -> int`
- `tcp_write_from(handle: int, data: Buffer) -> int`
- `tcp_write_all_from(handle: int, data: Buffer) -> int`
- `tcp_read_exact_into(handle: int, data: Buffer) -> int`
- `udp_bind_on(address: &str) -> int`
- `udp_connect_to(handle: int, address: &str) -> int`
- `udp_send_from(handle: int, data: Buffer) -> int`
- `udp_receive_into(handle: int, data: Buffer) -> int`
- `socket_local_into(handle: int, data: Buffer) -> int`
- `socket_peer_into(handle: int, data: Buffer) -> int`

```mika
import { Buffer } from @buffer
import { tcp_listen_on, socket_local_into, socket_close } from @net
func main() {
    listener = tcp_listen_on("127.0.0.1:0")
    addr = Buffer::alloc(64)
    n = socket_local_into(listener,addr)
    addr.truncate(n)
    println(addr.to_string())
    addr.free()
    status = socket_close(listener)
}
```

## Managed buffer subranges without extra slicing

`TcpSocket.read_into_at(buffer,index,count)`, `read_exact_into_at`, `write_from_at`,
`write_all_from_at` and `peek_into_at`, plus connected `UdpSocket.send_from_at`,
`receive_into_at` and `peek_into_at`, transfer directly using a validated range in
the existing managed buffer. No temporary Buffer slice or extra application-level copy is required; normal OS and hosted service transport copies still apply.
Invalid ranges return -3 and invalid/freed buffers return -2 before network I/O.
Indices and counts are byte-based, not characters; read/peek leave bytes outside
the requested range unchanged. TCP exact reads and all-writes preserve the underlying
socket timeout and partial-transfer semantics; a subsequent error may follow partial
I/O. UDP receives preserve datagram boundaries. Existing whole-buffer methods use
the same checks. See [real loopback example](../../examples/native/network_ranges.mika).
