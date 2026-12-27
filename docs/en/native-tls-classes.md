# TLS configuration, listener and stream classes

[Português (Brasil)](../pt-br/native-tls-classes.md)

Import `TlsConfig`, `TlsListener`, and `TlsStream` from `@tls`.
They use checked native TCP with Rustls in VM, ownership-checked source,
Cranelift JIT, and hosted PE/ELF AOT. Trust and hostname validation remain
mandatory. See [complete raw TLS ABI](native_services_tls.md).

## TlsConfig

| Method | Result |
|---|---|
| TlsConfig::client() | Client with bundled public WebPKI roots |
| TlsConfig::private_client() | Client with empty root store; must add private CA before successful handshake |
| TlsConfig::server(certificate: Buffer, private_key: Buffer) | Server config, single DER leaf and key |
| TlsConfig::server_chain(chain: Buffer, private_key: Buffer) | Leaf-first length-prefixed DER chain and DER key |
| TlsConfig::server_pem(chain: Buffer, private_key: Buffer) | Read a leaf-first PEM chain and unencrypted PEM private key. A mismatched pair fails with -12. |
| status(), valid() | 0 live, negative error; bool validity |
| add_root(certificate: Buffer) | Add trusted DER CA to client |
| alpn(protocol) | Set one ALPN ID (1–255 bytes); empty clears list |
| alpn_list(wire: Buffer) | Set multiple ALPN IDs, one-byte length-prefixed sequence |
| connect(address, verified_name, timeout_ms) | Verified TlsStream from client config |
| listen(address) | TlsListener from server config |
| close() | Release only config |

No accept-all option. Empty trust store is fail-closed, not insecure.
The TCP address and verified DNS/IP name are separate. Server config accepts
PKCS#8/SEC1/PKCS#1 DER key and DER certs. A chain uses four-byte LE length
before each certificate. Do not reuse public test keys in production.
Free private key Buffers after successful config creation. A listener or
connected stream retains its configuration even if the original config closes.

## TlsListener

| Method | Result |
|---|---|
| status(), valid() | Live handle status and bool |
| local_address(output: Buffer) | Actual bound address (port 0 is ephemeral) |
| accept(timeout_ms) | New server TlsStream after handshake |
| close() | Release listener, not accepted streams |

## TlsStream

| Method | Result |
|---|---|
| status(), valid() | Registered handle, not proof remote peer is still connected |
| receive(output: Buffer), read_into(output: Buffer) | Read chunk, 0 EOF; first truncates, second preserves capacity |
| write(data: Buffer), write_all(data: Buffer) | Partial write or loop until complete |
| read_timeout(milliseconds), write_timeout(milliseconds) | Set per-operation deadlines |
| local_address(output: Buffer), peer_address(output: Buffer) | Socket addresses |
| alpn(output: Buffer), version(), cipher() | Negotiated ALPN bytes, TLS version/cipher numeric IDs |
| flush() | Flush pending encrypted output |
| shutdown() | Send close-notify; close still required |
| close() | Release stream |

Counts and statuses preserve the underlying TLS API. On a successful
receive/address/ALPN output, Buffer truncates to bytes written; on an error it
remains unchanged. write_all can have sent some bytes before a subsequent error;
its deadline is the configured timeout for each native write rather than a
whole-message deadline. Each config/listener/stream is separate, copies alias
their handle and close invalidates aliases. Internal read-only opcode 620
returns handle kind (1 client, 2 server, 3 listener, 4 stream, -2 stale).
It does not attempt a handshake or query network state. No mTLS, insecure
certificate bypass, concurrent native worker sharing or OS trust integration.

## Example: verified private-CA TLS with File and Buffer

A TLS server listens on local `127.0.0.1:8443` with a certificate valid for `localhost`. Place its trusted CA DER as `ca.der`. `File` reads the certificate into a managed Buffer, and `TlsConfig::private_client` verifies the peer.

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

Runnable file: [tls_buffer_client.mika](../../examples/native/tls_buffer_client.mika). Prints the live connection check and TLS version.

### Managed buffer subranges

`TlsStream.read_into_at(buffer,index,count)`, `write_from_at` and `write_all_from_at`
operate on a validated existing byte range without an intermediate Buffer copy.
Invalid ranges return -3, stale buffers -2. Receiving preserves bytes outside
the requested range. A read can return a short count; `write_all_from_at` may send
some bytes before an error and observes the existing per-write timeout. Certificate
verification and negotiated TLS settings are unchanged. The loopback conformance
fixture uses sentinels around the binary payload.

## HTTPS with HTTP/2 and HTTP/3

Pass the config to HttpServer::listen_https or HttpServer::listen_http3. Each listener uses an independent copy and sets ALPN. [Generate certificates, serve requests and test with curl](native-http-classes.md).
