# @tls — TLS client and server

**Recommended API:** [TLS classes](native-tls-classes.md), with independent instances and managed Buffers.

[Português (Brasil)](../pt-br/native_services_tls.md)

`@tls` implements real synchronous TLS 1.2/1.3 streams over TCP using rustls 0.23 with ring. It is independent of the origin-restricted `http_guarded` API; it does not modify that policy. Import named functions from `@tls` (alias `tls`) and binary helpers from `@buffer`. The 1,048,576-byte bank is private to each execution. Offsets and lengths are signed i64 byte counts; invalid physical ranges trap. Text is UTF-8 without NUL; TLS payloads are arbitrary bytes. Positive handles are opaque, not OS sockets or pointers. Negative results are errors; check before reuse and close all resources.

## Execution

```sh
astra run main.mika
astra run --owned main.mika
astra jit main.mika
astra native-services main.mika
mikasa vm native-services main.mika
```

Available in Astra VM, checked owned VM, Cranelift JIT (requires the `jit` feature), and genuine checked x86-64 PE/ELF AOT through `native-services`. The latter executes machine code with an explicit host I/O companion, not a Rust translation or interpreter fallback. It is not freestanding. `--wsl` executes ELF while services remain on the Windows host. The companion defaults to a 120-second process deadline (`--timeout-seconds`). These are unrestricted host services, not a sandbox; execute only trusted programs. The shared byte bank cannot be used concurrently by native spawned workers. See [shared services](native-services.md).

## Complete API

All functions return `int`; operation numbers identify the service ABI, but prefer named imports.

| Op | Public signature | Successful result |
| ---: | --- | --- |
| 600 | `func int tls_client_config(bundled_roots: int)` | Create client config (0: empty roots; 1: bundled roots) → config handle |
| 601 | `func int tls_add_root(config: int, offset: int, length: int)` | Add trusted DER CA → 0 |
| 602 | `func int tls_server_config(certificate: int, certificate_len: int, key: int, key_len: int)` | Create server config with leaf certificate and private key DER → config handle |
| 603 | `func int tls_set_alpn(config: int, offset: int, length: int)` | Set/clear ALPN list → 0 |
| 604 | `func int tls_connect(config: int, address: int, length: int, descriptor: int)` | Connect and complete verified handshake → stream handle |
| 605 | `func int tls_listen(config: int, address: int, length: int)` | Bind TLS listener → listener handle |
| 606 | `func int tls_accept(listener: int, timeout_ms: int)` | Accept and complete TLS handshake → stream handle |
| 607 | `func int tls_read(handle: int, offset: int, capacity: int)` | Read plaintext → byte count, 0 orderly EOF/empty request |
| 608 | `func int tls_write(handle: int, offset: int, length: int)` | Write plaintext → partial byte count, max 16 KiB |
| 609 | `func int tls_shutdown(handle: int)` | Send TLS close_notify → 0 |
| 610 | `func int tls_close(handle: int)` | Close config/listener/stream → 0 |
| 611 | `func int tls_local_addr(handle: int, offset: int, capacity: int)` | Local address (listener/stream) → UTF-8 byte count |
| 612 | `func int tls_peer_addr(handle: int, offset: int, capacity: int)` | Peer address (stream) → UTF-8 byte count |
| 613 | `func int tls_read_timeout(handle: int, timeout_ms: int)` | Set read timeout → 0 |
| 614 | `func int tls_write_timeout(handle: int, timeout_ms: int)` | Set write timeout → 0 |
| 615 | `func int tls_alpn(handle: int, offset: int, capacity: int)` | Negotiated ALPN bytes, 0 if none |
| 616 | `func int tls_version(handle: int)` | Numeric IANA version (0x0303/0x0304) |
| 617 | `func int tls_cipher(handle: int)` | Numeric IANA cipher suite |
| 618 | `func int tls_flush(handle: int)` | Flush pending TLS output → 0 |
| 619 | `func int tls_server_chain_config(chain: int, chain_len: int, key: int, key_len: int)` | Create server config from leaf-first DER chain and DER key → config handle |

## Client/server configuration and validation

Use `tls_client_config(1)` for bundled Mozilla/WebPKI trust anchors or `tls_client_config(0)` for an empty store, then `tls_add_root` for trusted DER roots. The client verifies chain, validity and DNS/IP SAN; no insecure or accept-all mode. The TCP address and verified name are independent. TLS servers accept caller-provided DER certificates/keys; no client certificate authentication. To serve TLS, load certificate and key into the bank, configure the server and optional ALPN, bind with `tls_listen`, query the actual bound address with `tls_local_addr` (port 0 for ephemeral ports), then `tls_accept`. A separate client execution connects; the returned stream supports read/write. The listener retains its server config snapshot even if the original handle closes. At most 1,024 TLS handles per execution, never reused; at most 512 roots.

## Descriptors and binary layouts

`tls_connect` takes UTF-8 `host:port` (IPv6 in brackets) and a 24-byte descriptor encoded as three signed little-endian i64 fields. Verified DNS/IP name has no port or IPv6 brackets. Addresses/names must be 1–1,024 bytes. Use `buffer_write_i64`.

| Offset | Field |
| ---: | --- |
| +0 | Verified server-name bank offset |
| +8 | Server-name byte length |
| +16 | Connection/handshake timeout (ms) |

`tls_set_alpn`: concatenate one-byte nonzero lengths followed by protocol bytes, unique nonempty protocols, at most 4 KiB; zero total length clears the list. `tls_alpn` returns raw negotiated bytes, no prefix. DER certificates and PKCS#1/PKCS#8/SEC1 private keys are ≤64 KiB each. `tls_server_chain_config` accepts up to 16 leaf-first DER certificates, each prefixed by a 4-byte unsigned little-endian length; include intermediates. Clear private-key input when done; the byte bank is not a secret vault.

## Local client example with TlsConfig and File

Run against a TLS server on `127.0.0.1:8443` whose certificate is valid for `localhost`; put the trusted CA DER in `ca.der` in the working directory. Open the file using `File::open_read`, read into a managed Buffer and use a verified `TlsConfig::private_client` before connecting. Never install the deterministic test CA system-wide.

```mika
// Local TLS server: 127.0.0.1:8443, DNS identity localhost.
// ca.der is the trusted CA in the working directory.
import { File } from @io
import { TlsConfig, TlsStream } from @tls
import { Buffer } from @buffer

func main() {
    file = File::open_read("ca.der")
    if !file.valid() { println(file.status()) return }
    ca = Buffer::alloc(65536)
    mut total = 0
    mut count = 1
    while count > 0 && total < ca.length() {
        count = file.read_into_at(ca,total,ca.length()-total)
        if count > 0 { total += count }
    }
    file.close()
    if total <= 0 || count < 0 { println(count); ca.free(); return }
    ca.truncate(total)
    config = TlsConfig::private_client()
    if !config.valid() { println(config.status()); ca.free(); return }
    added = config.add_root(ca)
    ca.free()
    if added != 0 { println(added); config.close(); return }

    stream = config.connect("127.0.0.1:8443","localhost",5000)
    config.close()
    println(stream.valid())
    if stream.valid() {
        println(stream.version())
        stream.shutdown()
        stream.close()
    } else { println(stream.status()) }
}
```

Runnable file: [tls_buffer_client.mika](../../examples/native/tls_buffer_client.mika). Prints `true` and 771 (TLS 1.2) or 772 (TLS 1.3) on success, then closes the stream.

## Reading, writing, timeouts

Reads and writes are partial (writes at most 16 KiB); loop using the returned count, advancing offsets. A failed write after accepting plaintext has ambiguous delivery and poisons the connection; do not blindly retry. `tls_shutdown` sends close_notify and forbids further writes but allows reads; abrupt transport EOF without close_notify is a TLS failure rather than orderly EOF. `tls_close` releases the OS transport even without close_notify. `tls_flush` flushes pending output.

Timeouts: 0 means infinite, otherwise 1..86,400,000 ms. Connect shares its deadline across resolved addresses and handshake, though OS DNS can block. Accept shares its deadline across TCP acceptance and handshake. Successful streams have 30-second default read/write timeouts covering all TLS records within each call.

## Errors and limits

| Code | Meaning |
| ---: | --- |
| -1 | Other OS failure |
| -2 | Invalid handle/type |
| -3 | Invalid input |
| -4 | Timeout |
| -6 | Insufficient output capacity |
| -7 | Connection refused |
| -8 | Address unavailable/in use |
| -9 | Disconnected/reset or write closed |
| -10 | Permission denied |
| -11 | Handle/root limit |
| -12 | Certificate validation/TLS protocol error |

Invalid bank ranges trap separately. Output byte counts do not include NUL. No mutual TLS, OS trust integration, custom revocation/OCSP policy, key logging/export, session-cache control, nonblocking/concurrent stream access or TLS adoption of existing sockets. The [local TLS runtime tests](../../crates/astra-vm/src/native_services/tls.rs) exercise real IPv4/IPv6 (when available), DNS/IP SAN, binary exchange, ALPN, deadlines, clean close, wrong identities, unknown CA and expired certificate. No external host is used. [HTTPS loopback example](../../examples/native/service_https_loopback.mika) exercises real validated TLS through HTTP. Related: [HTTP(S)](native_services_http.md), [TCP/UDP](native_services_net.md), [QUIC](native_services_quic.md), [MQTT](native_services_mqtt.md), [I/O](native_services_io.md).

## High-level API

These helpers use text or managed objects from [@buffer](native_services_buffer.md), without manually choosing global offsets. Handles and status codes follow the same low-level contract.

- `tls_connect_to(config: int, address: &str, name: &str, timeout_ms: int) -> int`
- `tls_read_into(handle: int, data: Buffer) -> int`
- `tls_write_from(handle: int, data: Buffer) -> int`
- `tls_add_root_buffer(handle: int, data: Buffer) -> int`
- `tls_local_into(handle: int, data: Buffer) -> int`

## PEM

621 · TlsConfig::server_pem(chain: Buffer, private_key: Buffer). Read a leaf-first PEM chain and unencrypted PEM private key. A mismatched pair fails with -12. Up to 16 certificates of 64 KiB each, at most 1 MiB of PEM chain data and 64 KiB of PEM key data. Clear the key buffer after use.
