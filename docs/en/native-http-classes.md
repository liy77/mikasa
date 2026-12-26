# HTTP client classes

[Português (Brasil)](../pt-br/native-http-classes.md)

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
| appendBody(data: Buffer) | Add to the end of the body, for one larger than the Buffer pool |
| bodyFile(path) | Send a file, read while it is sent |
| json(text) | Body and `Content-Type: application/json` |
| formField(name, value) | Add a field of a urlencoded form |
| part(name, fileName, mediaType, data: Buffer) | Add a part of a multipart/form-data body |
| bearer(key), query(name, value) | Authorization header; encoded query pair |
| timeout(milliseconds) | Set whole-request deadline; 0 removes it |
| compressed(), limit(bytes) | Gzip answers, unpacked; largest answer accepted (0: any) |
| crossOrigin(), systemRoots(), proxy(url) | Redirects may leave the origin; system certificates; proxy (empty: the system's) |
| connectAhead() | Connect in the background before the request is ready |
| redirects(limit) | Same-origin redirect limit; 0, the default, follows none |
| addRoot(certificate: Buffer) | Add trusted DER root CA |
| send() | New independent HttpResponse with the whole answer |
| start() | Returns at once; the answer arrives while the program goes on |
| sendToFile(path, limit) | Like send(), but a 2xx answer goes to the file, whole or not at all; other answers stay in the response |
| download(path) | Writes the answer to a file; bodyLength() is its size |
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
| wait(milliseconds) | After start(): 0 no answer yet, 1 status known, 2 body or its end readable |
| readLine(output: Buffer) | After start(): size of the next line, -15 after the last; keeps capacity |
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
capacity returns -6. Bodies, headers and open requests have no fixed limit;
the managed Buffer pool has 31 MiB, so read long answers in parts and build
long bodies with `appendBody` or `bodyFile`. After `start()`, `status()` is
negative when the request failed, `bodyLength()` is -15 while the size is not
known, and `close()` cancels the request. No automatic close: close both request and response explicitly.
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

Runnable file: [http_buffer_get.mika](../../examples/native/http_buffer_get.mika). Prints `200`, `5`, `hello`.

## Precise projects

`import {HttpRequest} from @http` also works with `syntax = "precise"`. Add the engine to `properties.kson`: `mikasa-http = { path = "../mikasa/crates/mikasa-http" }`. The methods are the same with Rust types: byte slices in place of Buffer, `Option` in place of -15, no `close()` (dropping an answer closes it). `sendLines(&cancel, |line| ...)` and `download(path, |done, total| ...)` report progress and can be stopped at any moment, `start()` returns an `HttpStream`.

## HTTP/1.1 server (Native AOT with services)

```mika
import { HttpServer, ServerRequest } from @http
func main() {
    server = HttpServer::listen("127.0.0.1:8080")
    if !server.valid() { println(server.status()); return }
    req = server.accept(10000)
    if req.valid() {
        println(req.target())
        status = req.respondText(200,"text/plain","Hello",1000)
        println(status)
    }
    _closed = server.close()
}
```

The same server classes are available in Astra VM, owned VM, and the service-backed
Native AOT profile (no Rust transpilation). Build with `astra native-services main.mika`.
See the [loopback test](../../examples/native/http_server.mika) for a complete
client/server exchange in one process. Feature-enabled JIT is covered by the same test
when enabled; generated Rust and Precise do not implement these classes.

- `HttpServer::listen(address)`: explicit numerical IPv4 or IPv6 socket address,
  including port 0; `address()` reports the bound port. Bind loopback by default.
- `accept(timeoutMs)`: deadline covers accept, request headers and complete body.
  Returns `ServerRequest`; `status()/valid()` work for both handles.
- `method(), target(), bodyLength(), bodyInto(Buffer)` expose the request;
  `headerInto(name, occurrence, Buffer)` is case-insensitive and preserves duplicates.
- `respond(status, contentType, Buffer, timeoutMs)` or `respondText(...)` sends a
  response and closes the exchange. HEAD omits the body. Invalid preflight arguments
  leave the request open; a write failure consumes it. `close()` discards a request
  or listener; aliases share the same handle.
- Each exchange is one HTTP/1.1 request with an origin-form target. Up to 16 KiB headers,
  64 header fields, 1 MiB body, and 32 total handles; timeouts 1–60,000 ms. Negative
  statuses: -2 stale/wrong kind, -3 bad argument, -4 timeout, -5 I/O, -6 buffer too small,
  -11 limit, -13 malformed framing, -15 missing header. No partial destination write
  on insufficient capacity. The parser rejects duplicate Content-Length, Transfer-Encoding,
  Expect, upgrade, missing Host, non-CRLF and absolute-form requests.
- No TLS listener, HTTP/2, chunked request body, persistent/pipelined connections,
  custom response headers or automatic concurrent routing. This is a bounded HTTP/1.1
  origin-server API, not a production reverse proxy or sandbox.
