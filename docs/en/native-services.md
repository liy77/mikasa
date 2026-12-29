# Shared native services

[Português (Brasil)](../pt-br/native-services.md)

The service libraries expose one native implementation to the Astra interpreter, the Cranelift JIT and checked x86-64 Ahead-of-Time (AOT) machine code. They do not translate Mikasa to Rust or substitute the interpreter when native execution fails.

Reserved Mikasa library imports use `@`: `@std`, `@quic`, `@mqtt`, `@tcp`, `@udp`, `@io`, `@http`, `@buffer`, `@data`, `@system`, `@tls`, `@net` and the other named modules (for example `@time`, `@sync`, `@atomic`). Spellings without `@`, such as `from fs` or `from mika`, are compile errors; `@http_legacy` and `@net_legacy` select the old `http` and `net` APIs. `@std` is the Mikasa library (`mika`/`cstd`), not Rust `std`. `dbg` and derives are language features and need no import; file modules still use explicit paths.

## Execution

```sh
astra run examples/native/data_buffer_roundtrip.mika
astra run --owned examples/native/data_buffer_roundtrip.mika
astra jit examples/native/data_buffer_roundtrip.mika
astra native-services examples/native/data_buffer_roundtrip.mika
```

The JIT requires a toolchain built with the jit feature. The last command checks the source, emits and executes a real PE (Windows) or ELF (Linux) image in a child process with the native runtime broker. Native programs that use no shared service retain the existing freestanding AOT mode. Service-backed AOT images require the companion runtime and are not freestanding executables. The broker owns the OS resources, not the guest's language execution. In this mode the guest stdin is reserved for the private runtime channel; stdin_read accesses the actual host stdin.

Run only trusted programs. Native services are intentionally unrestricted host I/O (within process and resource bounds), not a sandbox. The guarded execution path does not grant these operations. The byte bank is private to an execution, and handles are checked in the owning library. The current API does not share service state with native workers or expose arbitrary pointers. Static capabilities are conservative.

The --wsl option executes ELF in WSL while the broker stays on the Windows host; paths, process ID and environment belong to the broker host. The --timeout-seconds limit (default 120) protects child execution, not compilation time. Use `mikasa run --services --timeout-seconds 0 main.mika` for a resident service with no outer deadline. Direct subprocesses are bounded, not entire process trees.

## Managed Buffer (recommended) and raw bank reference

For new programs, import `Buffer` from `@buffer` and library classes. `Buffer::alloc`, `Buffer::from` and `Buffer::from_bytes` manage allocations; `get`, `set`, `slice`, `truncate`, `to_string` and `free` operate on objects without global offsets. Check results before shrinking capacity and free Buffers when done. The byte bank and descriptors below are ABI compatibility reference.

The physical bank is 32 MiB (33,554,432 bytes): the first MiB is reserved for direct service offsets and the remaining 31 MiB for managed Buffer allocations. Service calls can access only the direct area and the live managed extent; do not use manually chosen offsets in the pool. Offsets and lengths are bytes, not Unicode scalar indices. All physical buffer accesses are checked; the library never hands out raw pointers or OS descriptors. Incoming text is UTF-8. Library functions return integers: sizes, status values or positive library-local handles, with negative values for expected failures. Invalid ABI calls may trap. Each library documents its negative codes. Always check a handle or length before using it. An output capacity is explicit and does not include a trailing NUL.

On Windows the launcher maps the bank section of the program image, so a service call passes only its numbers over the pipe and both sides read and write the same bank. Where the section cannot be mapped, and on Linux, the live extent travels with each call. The program sees no difference beyond speed.

Use @buffer to write/read bytes, fill and copy ranges, write UTF-8 text and encode/decode little-endian signed i64 descriptor fields. Do not reuse overlapping active input/output descriptors except where the reference explicitly allows it. Handles are not interchangeable among libraries and must be closed.

## Libraries

| Module | APIs |
| --- | --- |
| [`@buffer`](native_services_buffer.md) | checked binary bank, UTF-8 and descriptors |
| [`@net`](native_services_net.md) | TCP clients and listeners, accept, partial read/write, shutdown, UDP bind/connect, datagrams, DNS, IPv4/IPv6, socket options |
| [`@io`](native_services_io.md) | file handles, binary read/write/seek, metadata, directory operations, environment overlay, explicit processes and captured output |
| [`@mqtt`](native_services_mqtt.md) | MQTT connection, subscription, unsubscribe, publish, polling, QoS and TLS configuration |
| [`@quic`](native_services_quic.md) | QUIC client/server endpoints, TLS validation, connection, bidirectional and unidirectional streams, datagrams |
| [`@data`](native_services_data.md) | SHA-256/SHA-512, HMAC-SHA256, CSPRNG, hex, base64 and bounded zlib |
| [`@tls`](native_services_tls.md) | TLS client/server configuration, certificate validation, TLS streams, ALPN, negotiated parameters |
| [`@http`](native_services_http.md) | HTTP(S) client, methods, headers, body, status, same-origin redirects |
| [`@system`](native_services_system.md) | Unix wall time, per-execution monotonic clock, sleep, actual process ID, parallelism and host paths |

The TCP/UDP and I/O services use OS networking and filesystem APIs; MQTT uses a protocol implementation and QUIC uses a standards-based QUIC library with TLS. No raw cryptography or transport is simulated. See the per-library ABI documents in the repository: [TCP/UDP](native_services_net.md), [I/O](native_services_io.md), [MQTT](native_services_mqtt.md), [QUIC](native_services_quic.md), [TLS](native_services_tls.md), [HTTP](native_services_http.md), [system](native_services_system.md).

The short names tcp, udp, io, mqtt, quic and tls also resolve to the shared service libraries. The equivalent compiler command is mikasa vm native-services FILE.mika.

**Individual guides:** [QUIC](native_services_quic.md) · [MQTT](native_services_mqtt.md) · [TCP](native_services_tcp.md) · [UDP](native_services_udp.md) · [TLS](native_services_tls.md) · [HTTP(S)](native_services_http.md) · [I/O](native_services_io.md) · [buffer](native_services_buffer.md) · [data](native_services_data.md) · [system](native_services_system.md).

## Example: managed Buffer, Crypto and Binary

The recommended API is the managed `Buffer` class and the library's object methods. No user-chosen offsets, pointer-like integers or manually populated descriptors are required for this example.

```mika
import { Buffer } from @buffer
import { Crypto, Binary } from @data

func main() {
    input = Buffer::from("abc")
    digest = Crypto::sha256(input)
    text = Binary::hex_encode(digest)
    println(text.to_string())
    encoded = Binary::base64_encode(input)
    decoded = Buffer::alloc(input.length())
    n = Binary::base64_decode_into(encoded,decoded)
    if n >= 0 {
        decoded.truncate(n)
        println(decoded.to_string() == input.to_string())
    }
    decoded.free()
    encoded.free()
    text.free()
    digest.free()
    input.free()
}
```

Runnable file: [data_buffer_roundtrip.mika](../../examples/native/data_buffer_roundtrip.mika). Prints SHA-256 of `abc` and confirms Base64 round-trip.

## Data representation

`sha256` and `sha512` write binary digests of 32 and 64 bytes. `hmac_sha256` accepts a descriptor of 32 bytes containing four signed little-endian i64 fields: key offset, key length, message offset, message length.

The hex/base64 codecs use lowercase hex and canonical padded RFC 4648 base64. Decode rejects malformed input, noncanonical padding and invalid digits. Zlib decode enforces the destination capacity and validates the entire encoded frame. `secure_random` uses the OS cryptographic provider; it is not a pseudo-random generator for reproducible tests.

These are shared service APIs, not a claim of complete Rust language/trait or arbitrary generic type parity. The existing freestanding direct-native and hosted/guarded APIs remain distinct. See the [native streams guide](astra-native-streams.md) for the original low-level standalone ABI.

## Function names

| Module | Functions |
| --- | --- |
| [`@buffer`](native_services_buffer.md) | `buffer_get`, `buffer_set`, `buffer_fill`, `buffer_copy`, `buffer_write_text`, `buffer_write_i64`, `buffer_read_i64` |
| [`@net`](native_services_net.md) | `tcp_connect`, `tcp_listen`, `tcp_accept`, `tcp_read`, `tcp_write`, `tcp_shutdown`, `socket_close`, `local_addr`, `peer_addr`, `read_timeout`, `write_timeout`, `tcp_set_nodelay`, `udp_bind`, `udp_connect`, `udp_send`, `udp_recv`, `udp_send_to`, `udp_recv_from`, `udp_set_broadcast`, `socket_set_ttl`, `tcp_peek`, `udp_peek`, `socket_nonblocking`, `resolve`, `socket_ttl`, `tcp_nodelay`, `udp_broadcast`, `socket_clone`, `tcp_write_all`, `tcp_read_exact`, `socket_take_error`, `udp_join_multicast_v4`, `udp_leave_multicast_v4`, `udp_join_multicast_v6`, `udp_leave_multicast_v6`, `udp_set_multicast_loop_v4`, `udp_multicast_loop_v4`, `udp_set_multicast_loop_v6`, `udp_multicast_loop_v6`, `udp_set_multicast_ttl_v4`, `udp_multicast_ttl_v4`, `socket_read_timeout`, `socket_write_timeout` |
| [`@io`](native_services_io.md) | `file_open`, `file_read`, `file_write_all`, `file_seek`, `file_flush`, `io_close`, `path_metadata`, `file_metadata`, `dir_create`, `dir_list`, `file_unlink`, `dir_remove`, `env_get`, `env_set`, `env_unset`, `process_run`, `process_status`, `process_stdout`, `process_stderr`, `file_sync`, `file_set_len`, `file_rename`, `process_output_len`, `process_run_with_input`, `stdin_read`, `stdout_write`, `stderr_write`, `stdout_flush`, `stderr_flush` |
| [`@data`](native_services_data.md) | `sha256`, `sha512`, `secure_random`, `hmac_sha256`, `hex_encode`, `hex_decode`, `base64_encode`, `base64_decode`, `zlib_compress`, `zlib_decompress` |
| [`@mqtt`](native_services_mqtt.md) | `mqtt_connect`, `mqtt_disconnect`, `mqtt_subscribe`, `mqtt_unsubscribe`, `mqtt_publish`, `mqtt_poll`, `mqtt_ping`, `mqtt_reconnect`, `mqtt_status`, `mqtt_close` |
| [`@quic`](native_services_quic.md) | `quic_server`, `quic_client`, `quic_local_addr`, `quic_connect`, `quic_accept`, `quic_remote_addr`, `quic_endpoint_close`, `quic_connection_close`, `quic_open_bidi`, `quic_accept_bidi`, `quic_open_uni`, `quic_accept_uni`, `quic_write`, `quic_read`, `quic_finish`, `quic_reset`, `quic_stop`, `quic_stream_close`, `quic_datagram_send`, `quic_datagram_read`, `quic_datagram_max` |
| [`@tls`](native_services_tls.md) | `tls_client_config`, `tls_add_root`, `tls_server_config`, `tls_set_alpn`, `tls_connect`, `tls_listen`, `tls_accept`, `tls_read`, `tls_write`, `tls_shutdown`, `tls_close`, `tls_local_addr`, `tls_peer_addr`, `tls_read_timeout`, `tls_write_timeout`, `tls_alpn`, `tls_version`, `tls_cipher`, `tls_flush`, `tls_server_chain_config` |
| [`@system`](native_services_system.md) | `wall_ns`, `wall_ms`, `monotonic_ns`, `monotonic_ms`, `system_sleep_ns`, `system_sleep_ms`, `process_id`, `available_parallelism`, `current_dir`, `temp_dir`, `current_exe`, `platform`, `architecture` |
| [`@http`](native_services_http.md) | `http_request`, `http_append_header`, `http_set_body`, `http_set_timeout`, `http_set_redirect_limit`, `http_send`, `http_status`, `http_headers`, `http_body_read`, `http_close`, `http_add_root`, `http_final_url`, `http_body_len` |

## More native libraries

- [@buffer](native_services_buffer.md): managed Buffer class and object-based interfaces.
- [@ws](native_services_ws.md): real WebSocket and WSS.
- [@cpu](native-cpu.md): per-core metrics and affinity where supported.
- [@gpu](native_services_gpu.md): GPU selection and real device computation.
- [@async](native_services_tasks.md): native tasks and promises with bounded workers.
- [@events](native-events.md): local emitters, subscriptions and instance-specific event queues. The text API also runs on the Rust backend.
- [@pubsub](native_services_pubsub.md): local TCP prefix publication/subscription. The Rust text API uses the same TCP core.
- [@math](native-math.md): f32/f64 calculations, statistics, matrices and FFT.
- [@zlib_fast](native_services_zlib_fast.md) and [@zip](native_services_zip.md): measured compression and ZIP archives.
- [Document](native-easy-formats.md) and [@formats](native-formats.md): JSON, TOML, KSON and XML parse, queries, edits and serialization.
- [@system](native_services_system.md): host system information and metrics.
