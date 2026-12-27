# QUIC endpoint, connection and stream classes

[English](en/native-quic-classes.md) · [Português (Brasil)](pt-br/native-quic-classes.md)

Import `QuicEndpoint`, `QuicConnection`, and `QuicStream` from `@quic`.
They wrap actual QUIC v1 (Quinn/Rustls TLS 1.3) over UDP on VM, ownership-checked
source, JIT and hosted PE/ELF AOT. They do not implement HTTP/3 or expose
plaintext/insecure mode. See [complete raw QUIC ABI](native_services_quic.md).

## QuicEndpoint

| Method | Result |
|---|---|
| QuicEndpoint::client(address, alpn) | Bind client using public WebPKI trust |
| QuicEndpoint::client_with_root(address, alpn, certificate: Buffer) | Use one private trusted DER CA |
| QuicEndpoint::client_with_roots(address, alpn, roots: Buffer) | Length-prefixed DER CA list; empty selects public trust |
| QuicEndpoint::server(address, alpn, certificate: Buffer, private_key: Buffer) | Bind verified QUIC server using leaf and DER key |
| QuicEndpoint::server_chain(address, alpn, chain: Buffer, private_key: Buffer) | Server with leaf-first DER chain list |
| status(), valid() | Registered endpoint status and bool |
| local_address(output: Buffer) | Actual bind address |
| connect(address, verified_name, timeout_ms) | Verified connection |
| accept(timeout_ms) | Incoming authenticated-TLS connection |
| close(), close_with(error_code, reason) | Close endpoint and its descendants |

Both sides must agree on ALPN 1–255 bytes. Socket addresses are numeric and
separate from verified name; a bind port of 0 is ephemeral. Client root list
replaces public trust when nonempty. Chain/list records have four-byte unsigned
LE DER length then DER bytes. Single-certificate constructors perform that
packing for you. There is no mTLS.

## QuicConnection

| Method | Result |
|---|---|
| status(), valid() | Registered connection (not evidence of peer availability) |
| peer_address(output: Buffer) | Peer numeric address |
| open_bidi(timeout_ms), accept_bidi(timeout_ms) | Bidirectional stream |
| open_uni(timeout_ms), accept_uni(timeout_ms) | Writable/readable unidirectional stream |
| max_datagram() | Negotiated maximum datagram bytes or 0 unsupported |
| send_datagram(data: Buffer, timeout_ms) | Send unreliable datagram |
| receive_datagram(data: Buffer, timeout_ms) | Receive one complete datagram |
| close(), close_with(error_code, reason) | Close connection and its streams |

## QuicStream

| Method | Result |
|---|---|
| status(), valid() | Registered stream (not evidence both halves remain open) |
| receive(data: Buffer, timeout_ms), read_into(data: Buffer, timeout_ms) | Read chunk, 0 EOF |
| write(data: Buffer, timeout_ms), write_all(data: Buffer, timeout_ms) | Partial or repeated write |
| finish() | FIN writable half |
| reset(error_code), stop(error_code) | Abort send or receive half |
| close() | Release stream |

Read/receive methods require a Buffer with enough capacity; receive, address,
and datagram output truncate on successful copy, read_into preserves capacity.
write_all repeats partial writes, with the timeout applying to each native
write. Close reason uses UTF-8 up to 1024 bytes and error_code must fit QUIC
VarInt (0–2^62−1). All timeout values are 1–60,000 ms. Invalid local wrapper
arguments return -3; stale or wrong-kind class handles return -2. Raw transport,
TLS verification, timeouts and incompatible stream half errors retain the
existing QUIC runtime trap semantics (no silent downgrade or fabricated
negative result). Constructor/status validity refers to registered handles,
not a health check. Read-only opcode 423 reports endpoint=1, connection=2,
stream=3 or stale=-2 without starting the runtime or performing I/O.

Copies alias a handle; close invalidates aliases. Endpoint close invalidates
connections and streams; connection close invalidates its streams. Independent
client/server endpoints and opened streams have their own IDs. No native
worker state sharing.

## Example: independent local endpoint

This binds one real QUIC socket to loopback with an ephemeral port. It does not
connect or perform TLS. The example easy_quic_class_loopback.mika uses the
existing verified native_quic_service peer, trusted test CA, real stream and
binary echo; never use the test private key in production.

```mika
import { QuicEndpoint } from @quic
import { Buffer } from @buffer

func main() {
    endpoint = QuicEndpoint::client("127.0.0.1:0","mika-quic/1")
    if endpoint.valid() {
        addr = Buffer::alloc(128)
        if endpoint.local_address(addr) > 0 { println(addr.to_string()) }
        addr.free()
        endpoint.close()
    } else { println(endpoint.status()) }
}
```
