# HTTP client classes

[English](en/native-http-classes.md) · [Português (Brasil)](pt-br/native-http-classes.md)

Import `HttpRequest` and `HttpResponse` from `@http`. The classes wrap the
real reqwest/rustls service; they work in VM, ownership-checked source,
Cranelift JIT and hosted PE/ELF AOT. They are not a Rust-transpiling fallback,
freestanding AOT, or the origin-restricted http_guarded API. See the
[complete raw HTTP ABI](native_services_http.md) for limits and status codes.

## HttpRequest

| Method | Result |
|---|---|
| HttpRequest::create(method, url) | Request with arbitrary valid HTTP method |
| HttpRequest::get(url), HttpRequest::post(url) | GET or POST request |
| status(), valid() | 0 if registered, negative error if stale/failed; bool validity |
| header(name, value) | Append a text header; 0 or error |
| headerBytes(name, value: Buffer) | Append a binary header |
| body(data: Buffer), bodyText(text) | Replace body with copied bytes |
| timeout(milliseconds) | Set whole-request deadline; 1–86,400,000 ms |
| redirects(limit) | Same-origin redirect limit 0–10 |
| addRoot(certificate: Buffer) | Add trusted DER root CA |
| send() | New independent HttpResponse |
| close() | Release request, 0 on success |

Duplicate header names are preserved, and forbidden hop-by-hop/automatic
headers are rejected. HTTPS verifies the server's chain, validity and hostname;
custom trust roots supplement bundled WebPKI roots, never disable verification.
No environment-dependent implicit shell or certificate bypass is added. A
request can be reused; sending produces a separate response handle.

## HttpResponse

| Method | Result |
|---|---|
| valid() | True while response handle is live (including 4xx/5xx) |
| status() | Real HTTP status code, or negative service error |
| ok() | True for 2xx, false for failed/stale or non-2xx |
| bodyLength() | Retained full body length in bytes |
| receive(output: Buffer) | Next body chunk, truncate buffer on success |
| readInto(output: Buffer) | Next body chunk, preserve Buffer capacity |
| finalUrl(output: Buffer) | Final URL, truncate on success |
| headers(output: Buffer) | Complete binary header record sequence |
| header(name, output: Buffer) | First matching header value copied to Buffer |
| headerAt(name, occurrence, output: Buffer) | Zero-based matching duplicate, case-insensitive names |
| close() | Release response, 0 on success |

Output methods return byte count, 0 EOF for body reads, or negative status.
They do not resize on a service error. `header`/ `headerAt` return -15 when
a header occurrence is absent (distinct from stale handle -2); insufficient
capacity returns -6. These class helpers use a temporary 64 KiB Buffer to
read the bounded header table. Response bodies are retained by the service
up to 8 MiB per response and 32 MiB total; read chunks, because the managed
Buffer pool is shared across all live allocations (31 MiB total). Request bodies support up to 1 MiB through the
raw API; the class has the managed pool's remaining capacity as an additional
bound. No automatic close: close both request and response explicitly.
Copied class values alias the same handle; closing one invalidates aliases.
Different constructors and send calls allocate independent resources.
Internal read-only operation 663 distinguishes request (1), response (2) and
stale (-2). It performs no I/O or state mutation.

## Example: local HTTP GET with managed Buffer

Start a local server at `127.0.0.1:8080` responding with `hello`. Use class methods for headers, deadline, response and buffered body.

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
    println(response.bodyLength())
    chunk = Buffer::alloc(4096)
    mut count = response.readInto(chunk)
    while count > 0 {
        piece = chunk.slice(0,count)
        println(piece.toString())
        piece.free()
        count = response.readInto(chunk)
    }
    if count < 0 { println(count) }
    chunk.free()
    response.close()
    return
}
```

Runnable file: [http_buffer_get.mika](../examples/native/http_buffer_get.mika). Prints `200`, `5`, `hello`.
