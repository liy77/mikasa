# @http — HTTP and HTTPS client

**Recommended API:** [HTTP classes](native-http-classes.md), with independent instances and managed Buffers.

[Português (Brasil)](../pt-br/native_services_http.md)

`@http` is a real synchronous HTTP(S) client built on reqwest, an internal Tokio runtime and rustls with ring. It provides request methods, duplicate headers, binary bodies, response status, bounded same-origin redirects and verified HTTPS. It is an unrestricted host network service, distinct from the origin-restricted `http_guarded` API, whose policy is unchanged.

Import named functions from `@http` and helpers from `@buffer`. The checked 1,048,576-byte bank is private to each execution. Offsets and lengths are signed i64 byte counts. Text is UTF-8 without NUL; header values and bodies may contain binary bytes. Handles are positive opaque integers, not OS descriptors. Check negative results, close requests and responses separately; IDs are never reused. At most 32 HTTP handles can be open per execution, separate from TLS handles.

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

## Request construction and descriptors

The method must be a valid HTTP token, 1–32 bytes. URLs must be HTTP(S), with valid host/port, up to 4 KiB, without fragments, embedded credentials or whitespace. `http_append_header` appends and preserves duplicate names; the standard HTTP parser validates names and values. The client controls Host, Content-Length, Transfer-Encoding, Connection, Upgrade, TE, Trailer, Keep-Alive and proxy headers; caller values are rejected. The 16-byte value descriptor for `http_append_header` consists of two signed little-endian i64 fields, encoded with `buffer_write_i64`:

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

`http_headers` and `http_final_url` only copy if the complete output fits and can be reread. Request limit: 64 headers, 64 KiB serialized header bytes, names ≤256 bytes, values ≤8 KiB. `http_set_body` replaces body with a copy of the bank bytes, at most 1 MiB.

## Example: local GET request

Start a local HTTP server at `127.0.0.1:8080` that returns a text response to `/`. The example sets Accept via a value descriptor, sets a 5-second timeout, prints the HTTP status and full body size, and reads bytes in chunks. It closes both resources. For a 200 response with body `hello` (without newline), it prints 200, 5, then byte values 104, 101, 108, 108, 111.

```mika
import { buffer_write_text, buffer_write_i64, buffer_get } from @buffer
import { http_request, http_append_header, http_set_timeout, http_send, http_status, http_body_len, http_body_read, http_close } from @http

func main() {
    method_len = buffer_write_text(0,"GET")
    url_len = buffer_write_text(64,"http://127.0.0.1:8080/")
    request = http_request(0,method_len,64,url_len)
    if request <= 0 { println(request); return }
    name_len = buffer_write_text(256,"Accept")
    value_len = buffer_write_text(512,"text/plain")
    buffer_write_i64(768,512)
    buffer_write_i64(776,value_len)
    if http_append_header(request,256,name_len,768) != 0 || http_set_timeout(request,5000) != 0 {
        http_close(request)
        return
    }
    response = http_send(request)
    if response > 0 {
        println(http_status(response))
        println(http_body_len(response))
        mut count = http_body_read(response,4096,4096)
        while count > 0 {
            for i in 0..count { println(buffer_get(4096 + i)) }
            count = http_body_read(response,4096,4096)
        }
        if count < 0 { println(count) }
        http_close(response)
    } else { println(response) }
    http_close(request)
    return
}
```

For HTTPS and binary POST, use the [local HTTPS fixture](../../examples/native/service_https_loopback.mika), which expects a local HTTPS echo server returning 201, a `peer.addr` file containing its URL and a trusted `ca.der` file in the execution directory. It verifies three binary response bytes, explicit trusted CA and handle cleanup. [TLS test-only credentials](../../crates/astra-vm/src/native_services/test_tls/) are deterministic public fixtures, never production credentials. See [TLS](native_services_tls.md) for certificates and encrypted streams.

## HTTPS, redirects and deadlines

HTTPS uses bundled WebPKI trust anchors; `http_add_root` adds trusted DER CA certificates (up to 512 anchors total). TLS chain, validity and DNS/IP identity verification are always on. No insecure callback. Redirects disabled by default (3xx returned as-is); configure 1..10 to allow exact same-origin redirects. Origin includes scheme, host and port. Cross-origin or HTTPS downgrade fails, protecting arbitrary custom authorization headers; a separate explicit request may target a different authorized destination. No ambient proxy, automatic retries, persistent pool or automatic decompression.

Default whole-request timeout 30 seconds; valid range 1..86,400,000 ms, never infinite. Covers connection, redirects and full body download. `http_send` leaves request configuration reusable and returns a separate response handle that owns headers, URL, body and cursor. 4xx/5xx are status data, not transport errors. Body reads advance the cursor; zero means EOF or zero capacity. Response body limit 8 MiB per response, 32 MiB retained bodies total. Oversize fails (including chunked responses) rather than silently truncating; read in chunks within the bank. Compressed entity bytes are returned as received.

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

Invalid bank ranges trap separately. Failed `http_send` does not mint a response handle. A positive HTTP status such as 404 is not a negative failure. [Local runtime tests](../../crates/astra-vm/src/native_services/http_client.rs) exercise real HTTP(S), binary POST, duplicate response headers, 201/404, same-origin redirects and cross-origin rejection, body and timeout limits, rejection of untrusted HTTPS and successful explicit CA validation. No external host required.

Supported HTTP/1.1 with the repository's current dependency features. No HTTP server, claim of HTTP/2 or HTTP/3, configurable proxy, cookie jar, streaming upload/body callbacks, WebSocket or tunnel upgrade, mTLS or transparent compression. Related: [TLS](native_services_tls.md), [TCP/UDP](native_services_net.md), [I/O](native_services_io.md), [QUIC](native_services_quic.md), [MQTT](native_services_mqtt.md).

## High-level API

These helpers use text or managed objects from [@buffer](native_services_buffer.md), without manually choosing global offsets. Handles and status codes follow the same low-level contract.

- `http_request_url(method: &str, url: &str) -> int`
- `http_header_text(handle: int, name: &str, value: &str) -> int`
- `http_set_body_buffer(handle: int, data: Buffer) -> int`
- `http_read_body_into(handle: int, data: Buffer) -> int`
- `http_add_root_buffer(handle: int, data: Buffer) -> int`
