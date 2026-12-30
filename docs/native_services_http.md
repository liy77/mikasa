# @http — HTTP and HTTPS client

**Recommended API:** [HTTP classes](native-http-classes.md), with independent instances and managed [Buffer](native_services_buffer.md) objects.

[English](en/native_services_http.md) · [Português (Brasil)](pt-br/native_services_http.md)

`@http` is an HTTP/1.1, HTTP/2 and HTTP/3 client built on Hyper, reqwest, Tokio and rustls with ring ([crates/mikasa-http](../crates/mikasa-http/src/lib.rs)). The VM, the JIT, hosted AOT and generated Rust use the same engine. It keeps connections open between requests, runs any number of requests side by side, streams answers and uploads, writes downloads to files, and verifies HTTPS. It is an unrestricted host network service, distinct from the origin-restricted `http_guarded` API, whose policy is unchanged.

Import named functions from `@http` and helpers from `@buffer`. The checked 1,048,576-byte bank is private to each execution. Offsets and lengths are signed i64 byte counts. Text is UTF-8 without NUL; header values and bodies may contain binary bytes. Handles are positive opaque integers, not OS descriptors. Check negative results, close requests and responses separately; IDs are never reused. There is no fixed number of open handles; they are separate from TLS handles.

## Execution

```sh
astra run main.mika
astra run --owned main.mika
astra jit main.mika
astra native-services main.mika
mikasa vm native-services main.mika
```

Available in Astra VM, checked owned VM, Cranelift JIT (requires the `jit` feature), and real checked x86-64 PE/ELF AOT through `native-services`. AOT executes machine code with an explicit I/O host companion, not Rust translation or interpreter fallback. It is not freestanding. `--wsl` runs ELF while network operations stay on the Windows broker host. `--timeout-seconds` bounds the guest execution (default 120), independent of request-specific timeouts. Services are not a sandbox; run trusted programs only. Shared bank access is not available concurrently with native spawned workers. See [shared services](native-services.md).

## Complete API

All functions return `int`; operation numbers identify the service ABI, but prefer named imports.

| Op | Public signature | Successful result |
| ---: | --- | --- |
| 650 | `func int http_request(method: int, method_len: int, url: int, url_len: int)` | Create request from method and URL → request handle |
| 651 | `func int http_append_header(handle: int, name: int, name_len: int, descriptor: int)` | Append header using value descriptor → 0 |
| 652 | `func int http_set_body(handle: int, offset: int, length: int)` | Set/replace request body → 0 |
| 653 | `func int http_set_timeout(handle: int, timeout_ms: int)` | Set whole-request timeout in ms → 0 |
| 654 | `func int http_set_redirect_limit(handle: int, limit: int)` | Set maximum same-origin redirects → 0 |
| 655 | `func int http_send(handle: int)` | Send request and obtain response → response handle |
| 656 | `func int http_status(handle: int)` | HTTP status code |
| 657 | `func int http_headers(handle: int, offset: int, capacity: int)` | Copy complete serialized headers → byte count |
| 658 | `func int http_body_read(handle: int, offset: int, capacity: int)` | Read next body chunk → byte count; 0 EOF/empty request |
| 659 | `func int http_close(handle: int)` | Close request/response → 0 |
| 660 | `func int http_add_root(handle: int, offset: int, length: int)` | Add DER CA root for request → 0 |
| 661 | `func int http_final_url(handle: int, offset: int, capacity: int)` | Copy final response URL → byte count |
| 662 | `func int http_body_len(handle: int)` | Retained response body length in bytes |
| 677 | `func int http_start(handle: int)` | Send and return at once → handle of an answer still arriving; close cancels it |
| 678 | `func int http_wait(handle: int, milliseconds: int)` | Wait for news → 0 no answer yet, 1 status known, 2 body or its end readable |
| 666 | `func int http_set_option(handle: int, option: int, value: int)` | 1 cross-origin redirects, 2 system certificates, 3 largest answer in bytes (0: any), 4 gzip → 0 |
| 667 | `func int http_append_body(handle: int, offset: int, length: int)` | Append to the request body → 0 |
| 668 | `func int http_set_body_path(handle: int, path: int, path_len: int)` | Send a file as the body, read while it is sent → 0 |
| 669 | `func int http_download(handle: int, path: int, path_len: int)` | Write the answer to a file → response handle |
| 670 | `func int http_header_get(handle: int, name: int, name_len: int, descriptor: int)` | Copy one header; descriptor: occurrence, output offset, capacity → byte count or -15 |
| 671 | `func int http_set_proxy(handle: int, url: int, url_len: int)` | Use a proxy; empty: the one of the system → 0 |
| 672 | `func int http_connect_ahead(handle: int)` | Connect to the host in the background → 0 |
| 673 | `func int http_add_query(handle: int, name: int, name_len: int, descriptor: int)` | Add an encoded query pair → 0 |
| 674 | `func int http_add_form_field(handle: int, name: int, name_len: int, descriptor: int)` | Add a urlencoded form field → 0 |
| 675 | `func int http_add_part(handle: int, descriptor: int)` | Add a multipart part; descriptor: offset and length of name, file name, media type, data → 0 |
| 676 | `func int http_read_line(handle: int, offset: int, capacity: int)` | Next line of an answer still arriving → byte count, -15 after the last |

## Request construction and descriptors

The method must be a valid HTTP token. URLs must be HTTP(S), with valid host/port, without fragments, embedded credentials or whitespace. `http_append_header` appends and preserves duplicate names; the standard HTTP parser validates names and values. The client controls Host, Content-Length, Transfer-Encoding, Connection, Upgrade, TE, Trailer, Keep-Alive and proxy headers; caller values are rejected. The 16-byte value descriptor for `http_append_header` consists of two signed little-endian i64 fields, encoded with `buffer_write_i64`:

| Offset | Field |
| ---: | --- |
| +0 | Header value bank offset |
| +8 | Header value byte length |

`http_headers` returns the full sequence of serialized response-header records, without NUL terminators. Read using `buffer_get` and advance the cursor by `6 + name_len + value_len` for each record.

| Relative offset | Representation |
| ---: | --- |
| +0 | u16 little-endian name byte length |
| +2 | u32 little-endian value byte length |
| +6 | Name bytes, then raw value bytes |

`http_headers` and `http_final_url` only copy if the complete output fits and can be reread; `http_header_get` copies a single header. Headers, addresses and bodies have no fixed limit. `http_set_body` replaces the body with a copy of the bank bytes. For a body larger than the bank, call `http_append_body` as often as needed or send a file with `http_set_body_file`.

## Example: local GET with HttpRequest and HttpResponse

Start a local HTTP server at `127.0.0.1:8080` returning the text `hello` at `/`. Configure headers and timeout on `HttpRequest`. Read response chunks into [Buffer](native_services_buffer.md), copy only initialized bytes with `slice`, then close the response.

```mika
// Local HTTP server: 127.0.0.1:8080 returns "hello" at /.
import { HttpRequest, HttpResponse } from @http
import { Buffer } from @buffer

func main() {
    request = HttpRequest::get("http://127.0.0.1:8080/")
    if !request.valid() { println(request.status()) return }
    if request.header("Accept","text/plain") != 0 || request.timeout(5000) != 0 {
        request.close()
        return
    }
    response = request.send()
    request.close()
    if !response.valid() { println(response.status()) return }
    println(response.status())
    println(response.body_length())
    chunk = Buffer::alloc(4096)
    mut count = response.read_into(chunk)
    while count > 0 {
        piece = chunk.slice(0,count)
        println(piece.to_string())
        piece.free()
        count = response.read_into(chunk)
    }
    if count < 0 { println(count) }
    chunk.free()
    response.close()
    return
}
```

Runnable file: [http_buffer_get.mika](../examples/native/http_buffer_get.mika). For body `hello` without newline, prints `200`, `5`, `hello`.

See also the [HTTP/TLS/QUIC class fixture](../examples/native/network_classes_loopback.mika) with its test harness peers. The [raw HTTPS ABI fixture](../examples/native/service_https_loopback.mika) remains for low-level regression.

## HTTPS, redirects and deadlines

HTTPS uses bundled WebPKI trust anchors; `http_add_root` adds trusted DER CA certificates and option 2 those of the system. TLS chain, validity and DNS/IP identity verification are always on. No insecure callback. Redirects are disabled by default (3xx returned as-is); `http_set_redirect_limit` allows them inside the exact same origin (scheme, host and port), which protects custom authorization headers. Option 1 lets them leave the origin: use it only for requests without a key. No automatic retries. A proxy is used only after `http_set_proxy`, and gzip only after option 4.

The whole request has 30 seconds by default, connection, redirects and body included; `http_set_timeout` changes it and 0 removes it. Connecting alone never takes more than 15 seconds, and a download that brings nothing for 60 seconds has stalled (-4). 4xx/5xx are status data, not transport errors. Body reads advance the cursor; zero means EOF or zero capacity. Answers of any size are accepted; set option 3 for servers that are not trusted, and a larger answer then fails with -6 instead of being cut.

## Connections, streaming and side by side requests

For synchronous HTTP/1.1 GET and HEAD requests without a body and with default settings, the client can drive Hyper directly on the calling thread. This path caches up to eight idle connections. HTTP/1.1 over HTTPS, proxies, gzip, uploads and enabled redirects use reqwest. After streaming or preconnecting, reads from the same origin prefer the shared connection. The shared idle reuse window is 55 seconds.

For synchronous GET and HEAD requests without a body over HTTPS with HTTP/2 required (`protocol(2)`), the VM and hosted AOT also drive Hyper directly on the calling thread. Each thread keeps up to eight connections for one set of trust settings and drops them after 15 idle seconds or after an error. Before reuse, the client checks whether the server closed the connection. A request moves to a new connection only when Hyper returns it unwritten. The receive window is fixed at 8 MiB per stream, and when the previous exchange ended less than 1 ms ago the client polls for up to 175 µs before parking the thread. Cleartext HTTP/2, negotiated versions, HTTP/1.1 over HTTPS, proxies, gzip, uploads and enabled redirects use reqwest.

During bursts of synchronous GET or HEAD requests, the direct transport can poll for up to 96 µs before parking the thread. This trades extra CPU time for latency. It only applies when the previous reply took less than 250 µs and the connection was used less than 1 ms ago. Native AOT with services sends only scalar arguments for operations that need no byte bank, including operation 679 for `HttpRequest.send_checked`.

`http_send` waits for the whole answer. `http_start` returns at once, and any number of answers can arrive together: ask with `http_wait`, read with `http_body_read` (it waits for at least one byte) or `http_read_line` (server-sent events, NDJSON). `http_status` waits for the status; it is negative when the request failed. `http_close` cancels an answer that is still arriving. The network pauses when 4 MiB of an answer wait to be read. See the [streaming example](../examples/native/http_streaming.mika).

## Error codes and limits

| Code | Meaning |
| ---: | --- |
| -1 | Other OS/runtime failure |
| -2 | Invalid handle/type |
| -3 | Invalid input |
| -4 | Timeout |
| -6 | Output capacity or body size exceeded |
| -7 | Connection refused |
| -8 | Address unavailable/in use |
| -9 | Disconnected |
| -10 | Permission denied |
| -11 | Resource limit |
| -12 | TLS verification/protocol failure |
| -13 | Other HTTP transport/protocol failure |
| -14 | Invalid/excessive redirect |
| -15 | No such header, unknown length, or no more lines |
| -16 | Operation cancelled |

Invalid bank ranges trap separately. Failed `http_send` does not mint a response handle. A positive HTTP status such as 404 is not a negative failure. [Local runtime tests](../crates/astra-vm/src/native_services/http_client.rs) exercise real HTTP(S), binary POST, duplicate response headers, 201/404, same-origin redirects and cross-origin rejection, body and timeout limits, rejection of untrusted HTTPS and successful explicit CA validation. No external host required.

See [HttpServer](native-http-classes.md#httpserver) for HTTP/1.1, HTTP/2 and HTTP/3 listeners. No cookie jar, WebSocket or tunnel upgrade, or mTLS. Related: [WebSocket](native_services_ws.md), [TLS](native_services_tls.md), [TCP/UDP](native_services_net.md), [I/O](native_services_io.md), [QUIC](native_services_quic.md), [MQTT](native_services_mqtt.md).

## High-level API

These helpers use text or managed objects from [@buffer](native_services_buffer.md), without manually choosing global offsets. Handles and status codes follow the same low-level contract.

| Function | Result (int) |
|---|---|
| http_request_url(method: &str, url: &str) | Create a request handle from a method and URL. |
| http_header_text(handle: int, name: &str, value: &str) | Append a text header and return 0. |
| http_set_body_buffer(handle: int, data: [Buffer](native_services_buffer.md)) | Copy the bytes into the request body and return 0. |
| http_set_body_file(handle: int, path: &str) | Select a file for upload and return 0. |
| http_send_to_file(handle: int, path: &str, limit: int) | Return a response handle. Commit the file only on 2xx within the byte limit. |
| http_read_body_into(handle: int, data: [Buffer](native_services_buffer.md)) | Read the next chunk without shrinking the destination. Return the byte count or 0 at end. |
| http_add_root_buffer(handle: int, data: [Buffer](native_services_buffer.md)) | Add a trusted DER certificate and return 0. |

## Protocol selection and secure listeners

Operation 680 takes a request handle and version (0 to 3). Operation 681 reports the response protocol. For 1540, use the last two arguments for the TLS server config and transport (2 for HTTPS with HTTP/2 or HTTP/1.1, 3 for HTTP/3). Two zeros retain plain HTTP. Field 3 of 1543 reports the version. See [the class reference and HTTPS example](native-http-classes.md). HTTP/3 reuses QUIC sessions and supports gzip, HTTPS redirects and an unauthenticated SOCKS5 proxy with UDP ASSOCIATE. Select the version explicitly and allow UDP connectivity.
