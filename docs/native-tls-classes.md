# TLS configuration, listener and stream classes

[English](en/native-tls-classes.md) · [Português (Brasil)](pt-br/native-tls-classes.md)

Import `TlsConfig`, `TlsListener`, and `TlsStream` from `@tls`.
They use checked native TCP with Rustls in VM, ownership-checked source,
Cranelift JIT, and hosted PE/ELF AOT. Trust and hostname validation remain
mandatory. See [complete raw TLS ABI](native_services_tls.md).

## TlsConfig

| Method | Result |
|---|---|
| TlsConfig::client() | Client with bundled public WebPKI roots |
| TlsConfig::privateClient() | Client with empty root store; must add private CA before successful handshake |
| TlsConfig::server(certificate: Buffer, privateKey: Buffer) | Server config, single DER leaf and key |
| TlsConfig::serverChain(chain: Buffer, privateKey: Buffer) | Leaf-first length-prefixed DER chain and DER key |
| status(), valid() | 0 live, negative error; bool validity |
| addRoot(certificate: Buffer) | Add trusted DER CA to client |
| alpn(protocol) | Set one ALPN ID (1–255 bytes); empty clears list |
| alpnList(wire: Buffer) | Set multiple ALPN IDs, one-byte length-prefixed sequence |
| connect(address, verifiedName, timeout_ms) | Verified TlsStream from client config |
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
| localAddress(output: Buffer) | Actual bound address (port 0 is ephemeral) |
| accept(timeout_ms) | New server TlsStream after handshake |
| close() | Release listener, not accepted streams |

## TlsStream

| Method | Result |
|---|---|
| status(), valid() | Registered handle, not proof remote peer is still connected |
| receive(output: Buffer), readInto(output: Buffer) | Read chunk, 0 EOF; first truncates, second preserves capacity |
| write(data: Buffer), writeAll(data: Buffer) | Partial write or loop until complete |
| readTimeout(milliseconds), writeTimeout(milliseconds) | Set per-operation deadlines |
| localAddress(output: Buffer), peerAddress(output: Buffer) | Socket addresses |
| alpn(output: Buffer), version(), cipher() | Negotiated ALPN bytes, TLS version/cipher numeric IDs |
| flush() | Flush pending encrypted output |
| shutdown() | Send close-notify; close still required |
| close() | Release stream |

Counts and statuses preserve the underlying TLS API. On a successful
receive/address/ALPN output, Buffer truncates to bytes written; on an error it
remains unchanged. writeAll can have sent some bytes before a subsequent error;
its deadline is the configured timeout for each native write rather than a
whole-message deadline. Each config/listener/stream is separate, copies alias
their handle and close invalidates aliases. Internal read-only opcode 620
returns handle kind (1 client, 2 server, 3 listener, 4 stream, -2 stale).
It does not attempt a handshake or query network state. No mTLS, insecure
certificate bypass, concurrent native worker sharing or OS trust integration.

## Example: verified private-CA TLS

Start a verified TLS server on localhost:8443 with ALPN mika/1 and a certificate
valid for localhost; place the trusted CA DER at ca.der. The fixture
network_classes_loopback.mika exercises real loopback TLS using test CA material.

```mika
import { TlsConfig, TlsStream } from @tls
import { Buffer } from @buffer
import { file_open_path, file_read_into, io_close } from @io

func main() {
    ca = Buffer::alloc(8192)
    file = file_open_path("ca.der",1)
    if file <= 0 { ca.free(); return }
    count = file_read_into(file,ca)
    io_close(file)
    if count <= 0 { ca.free(); return }
    ca.truncate(count)
    config = TlsConfig::privateClient()
    if config.addRoot(ca) == 0 && config.alpn("mika/1") == 0 {
        stream = config.connect("127.0.0.1:8443","localhost",5000)
        if stream.valid() {
            println(stream.version())
            body = Buffer::from("ping")
            println(stream.writeAll(body))
            body.free()
            stream.close()
        } else { println(stream.status()) }
    }
    config.close()
    ca.free()
}
```
