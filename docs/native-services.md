# Shared native services

The service libraries expose one native implementation to the Astra interpreter, the Cranelift JIT and checked x86-64 Ahead-of-Time (AOT) machine code. They do not translate Mikasa to Rust or substitute the interpreter when native execution fails.

## Execution

```sh
astra run examples/native/service_composition.mika
astra run --owned examples/native/service_composition.mika
astra jit examples/native/service_composition.mika
astra native-services examples/native/service_composition.mika
```

The JIT requires a toolchain built with the jit feature. The last command checks the source, emits and executes a real PE (Windows) or ELF (Linux) image in a child process with the native runtime broker. Native programs that use no shared service retain the existing freestanding AOT mode. Service-backed AOT images require the companion runtime and are not freestanding executables. The broker owns the OS resources, not the guest's language execution. In this mode stdin is reserved for the private runtime channel.

Run only trusted programs. Native services are intentionally unrestricted host I/O (within process and resource bounds), not a sandbox. The guarded execution path does not grant these operations. The byte bank is private to an execution, and handles are checked in the owning library. The current API does not share service state with native workers or expose arbitrary pointers. Static capabilities are conservative.

## Binary bank and results

The bank is 1,048,576 bytes. Offsets and lengths are bytes, not Unicode scalar indices. All physical buffer accesses are checked; the library never hands out raw pointers or OS descriptors. Incoming text is UTF-8. Library functions return integers: sizes, status values or positive library-local handles, with negative values for expected failures. Invalid ABI calls may trap. Each library documents its negative codes. Always check a handle or length before using it. An output capacity is explicit and does not include a trailing NUL.

Use native_buffer to write/read bytes, fill and copy ranges, write UTF-8 text and encode/decode little-endian signed i64 descriptor fields. Do not reuse overlapping active input/output descriptors except where the reference explicitly allows it. Handles are not interchangeable among libraries and must be closed.

## Libraries

| Module | APIs |
| --- | --- |
| `native_buffer` | checked binary bank, UTF-8 and descriptors |
| `native_net` | TCP clients and listeners, accept, partial read/write, shutdown, UDP bind/connect, datagrams, DNS, IPv4/IPv6, socket options |
| `native_io` | file handles, binary read/write/seek, metadata, directory operations, environment overlay, explicit processes and captured output |
| `native_mqtt` | MQTT connection, subscription, unsubscribe, publish, polling, QoS and TLS configuration |
| `native_quic` | QUIC client/server endpoints, TLS validation, connection, bidirectional and unidirectional streams, datagrams |
| `native_data` | SHA-256/SHA-512, HMAC-SHA256, CSPRNG, hex, base64 and bounded zlib |
| `native_tls` | TLS client/server configuration, certificate validation, TLS streams, ALPN, negotiated parameters |
| `native_system` | Unix wall time, per-execution monotonic clock, sleep, actual process ID, parallelism and host paths |

The TCP/UDP and I/O services use OS networking and filesystem APIs; MQTT uses a protocol implementation and QUIC uses a standards-based QUIC library with TLS. No raw cryptography or transport is simulated. See the per-library ABI documents in the repository: [TCP/UDP](../native_services_net.md), [I/O](../native_services_io.md), [MQTT](../native_services_mqtt.md), [QUIC](../native_services_quic.md), [TLS](../native_services_tls.md), [system](../native_services_system.md).

## Example: hash bytes

```mika
import { buffer_write_text, buffer_get } from native_buffer
import { sha256, hex_encode } from native_data

func main() {
    count = buffer_write_text(0,"abc")
    digest = sha256(0,count,64,32)
    if digest == 32 {
        written = hex_encode(64,digest,128,64)
        println(written)
        println(buffer_get(128))
    }
}
```

The result is 64 hexadecimal characters; the first byte is 98 ('b').

## Data representation

`sha256` and `sha512` write binary digests of 32 and 64 bytes. `hmac_sha256` accepts a descriptor of 32 bytes containing four signed little-endian i64 fields: key offset, key length, message offset, message length.

The hex/base64 codecs use lowercase hex and canonical padded RFC 4648 base64. Decode rejects malformed input, noncanonical padding and invalid digits. Zlib decode enforces the destination capacity and validates the entire encoded frame. `secure_random` uses the OS cryptographic provider; it is not a pseudo-random generator for reproducible tests.

These are shared service APIs, not a claim of complete Rust language/trait or arbitrary generic type parity. The existing freestanding direct-native and hosted/guarded APIs remain distinct. See the [native streams guide](astra-native-streams.md) for the original low-level standalone ABI.
