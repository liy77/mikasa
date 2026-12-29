# HTTP client and server classes

[Português (Brasil)](../pt-br/native-http-classes.md)

Import `HttpRequest` and `HttpResponse` from `@http`. The classes wrap the
real Hyper, reqwest and rustls service; they work in VM, ownership-checked source,
Cranelift JIT and hosted PE/ELF AOT. They are not a Rust-transpiling fallback,
freestanding AOT, or the origin-restricted http_guarded API. See the
[complete raw HTTP ABI](native_services_http.md) for limits and status codes.

[Build and send](#httprequest) · [Read a response](#httpresponse) · [Listen](#httpserver) · [Reply](#serverrequest)

Configuration and close methods return 0 on success. Negative values indicate [service errors](native_services_http.md). Check each call. Copies share a handle. Close the request and each response separately.

## HttpRequest

| Method | Returns | Behavior |
|---|---|---|
| HttpRequest::create(method: &str, url: &str) | [HttpRequest](#httprequest) | Create a request with a valid HTTP method token and an absolute HTTP(S) URL. Credentials, fragments and whitespace are rejected. |
| HttpRequest::get(url: &str) | [HttpRequest](#httprequest) | Create a reusable GET request. Call send or start to perform I/O. |
| HttpRequest::post(url: &str) | [HttpRequest](#httprequest) | Create a POST request with an empty body. Choose a body format before sending. |
| HttpRequest::head(url: &str) | [HttpRequest](#httprequest) | HEAD requests metadata without a response body. |
| HttpRequest::put(url: &str) | [HttpRequest](#httprequest) | PUT sends a full replacement representation. |
| HttpRequest::patch(url: &str) | [HttpRequest](#httprequest) | PATCH sends partial changes in a format supported by the server. |
| HttpRequest::delete(url: &str) | [HttpRequest](#httprequest) | DELETE asks the server to remove the target resource. |
| HttpRequest::options(url: &str) | [HttpRequest](#httprequest) | OPTIONS requests the available communication options. |
| HttpRequest::trace(url: &str) | [HttpRequest](#httprequest) | TRACE asks for a diagnostic echo. Avoid sending sensitive data. |
| HttpRequest::connect(url: &str) | [HttpRequest](#httprequest) | Create a CONNECT request. The response API does not expose tunnels. |
| HttpRequest::query_request(url: &str) | [HttpRequest](#httprequest) | QUERY sends a query in the body. Set the server’s expected Content-Type. |
| protocol(version: int) | int | Select 0 (automatic), 1, 2 or 3. Returns 0 or -3 for an invalid selection. |
| status() | int | Return 0 for a live request, the construction error on failure or -2 after close. |
| valid() | bool | Check whether status() is 0 without connecting to the server. |
| header(name: &str, value: &str) | int | Append a text header. Duplicate fields are preserved. Transport headers such as Host and Content-Length are reserved. |
| header_bytes(name: &str, value: [Buffer](native_services_buffer.md)) | int | Copy a header value as bytes. Invalid header names and forbidden control bytes return -3. |
| body(data: [Buffer](native_services_buffer.md)) | int | Replace the body with a copy of the bytes. You can release the input after the call. |
| body_file(path: &str) | int | Check the file now and reopen it for streaming on each send. Keep it readable until the transfer ends. |
| body_text(text: &str) | int | Replace the body with the UTF-8 bytes of text. Set the media type separately. |
| timeout(milliseconds: int) | int | Set the deadline for the complete exchange, including the body. Default 30,000 ms. Zero disables it and a negative value returns -3. |
| redirects(limit: int) | int | Follow up to this many redirects within the same origin. Zero disables redirects by default. Negative limits return -3. |
| add_root(certificate: [Buffer](native_services_buffer.md)) | int | Trust an additional DER CA certificate. Invalid DER returns -12. Verification remains enabled. |
| append_body(data: [Buffer](native_services_buffer.md)) | int | Append copied bytes to an in-memory body. A file-backed body returns -3. |
| json(text: &str) | int | Replace the body with text and add Content-Type application/json. The text is not parsed. |
| bearer(key: &str) | int | Append an Authorization header with the Bearer scheme. Pass only the token. |
| query(name: &str, value: &str) | int | Percent-encode and append a name/value pair to the URL, preserving existing pairs. |
| form_field(name: &str, value: &str) | int | Start or extend an application/x-www-form-urlencoded body. The first field replaces any other body format. |
| part(name: &str, file_name: &str, media_type: &str, data: [Buffer](native_services_buffer.md)) | int | Add a multipart/form-data part. Use empty strings to omit the file name or media type. |
| cross_origin() | int | Allow redirects to other origins when redirects are enabled. Custom headers can travel with them. Avoid secrets in those fields. |
| system_roots() | int | Include the operating system’s trusted certificates alongside the bundled roots. |
| limit(bytes: int) | int | Bound the decoded response in bytes. Zero removes the bound. An oversized reply fails with -6. |
| compressed() | int | Negotiate gzip and decompress the response. Lengths refer to decoded bytes when known. |
| proxy(url: &str) | int | Connections are direct by default. For HTTP/1.1 and HTTP/2 pass the proxy URL or an empty string for system settings. HTTP/3 requires SOCKS5 with UDP ASSOCIATE when using a proxy. |
| connect_ahead() | int | Schedule a background HEAD to the origin root without the request path, query, headers or body. Success does not guarantee a connection. |
| start() | [HttpResponse](#httpresponse) | Start immediately and return a streaming response. Use wait and read_into or read_line. Closing the response cancels pending work. |
| download(path: &str) | [HttpResponse](#httpresponse) | Stream a 2xx body to the path and report bytes via body_length. An incomplete file is removed. Use send_to_file to preserve an existing file. |
| send_to_file(path: &str, limit: int) | [HttpResponse](#httpresponse) | Stage a 2xx body in a temporary file. Replace the destination only after success within the byte limit. Other statuses keep their body in memory. |
| send_checked(expected_status: int) | int | Buffer the entire reply, check its status and release it. Return the byte count, -13 for a status mismatch or -3 for an expected code outside 100–599. Transport errors propagate. |
| send() | [HttpResponse](#httpresponse) | Wait for the entire reply. Each call creates an independent response. Inspect status even for 4xx or 5xx. |
| close() | int | Release the request and invalidate its aliases. Responses already returned stay usable. |

Use `request.send_checked(200)` to measure a reply without retaining its handle. Zero is a valid empty body. Reuse the request and close it when finished. Use `send()` to inspect the actual status, headers or body. The VM and service-backed AOT support `send_checked`.

## HttpResponse

| Method | Returns | Behavior |
|---|---|---|
| valid() | bool | Check for a live response handle. A 404 or a pending stream can still be valid. |
| protocol() | int | Wait for headers and report 1, 2, 3 or a transport error. |
| status() | int | Return the HTTP code or a negative error. For streams this can wait for headers. |
| ok() | bool | Return true for HTTP status 200 through 299. |
| wait(milliseconds: int) | int | Wait for stream progress. Return 0 while pending, 1 for headers or 2 for readable bytes or end. A buffered response returns 2. |
| read_line(data: [Buffer](native_services_buffer.md)) | int | Read the next stream line without CR/LF. Zero means an empty line and -15 means end. On -6 retry with more space. |
| body_length() | int | Return total bytes buffered or saved, regardless of the read cursor. A stream with unknown length returns -15. |
| receive(data: [Buffer](native_services_buffer.md)) | int | Read the next chunk and shrink the destination to the bytes copied. Zero indicates end with a nonempty destination. |
| read_into(data: [Buffer](native_services_buffer.md)) | int | Read the next chunk without resizing. Reuse the same allocation and consume only the returned byte count. |
| final_url(data: [Buffer](native_services_buffer.md)) | int | Copy the final URL after redirects and trim the destination. Return the number of bytes. |
| headers(data: [Buffer](native_services_buffer.md)) | int | Copy all header records, including duplicates, in the binary format described in the ABI. Return bytes copied. |
| header(name: &str, data: [Buffer](native_services_buffer.md)) | int | Copy the first matching header ignoring case. Return its size or -15 if absent. |
| header_at(name: &str, occurrence: int, data: [Buffer](native_services_buffer.md)) | int | Copy a duplicate by zero-based index. Negative indices return -3 and missing entries return -15. |
| close() | int | Release this response and cancel pending reads. All aliases become stale. |

For a large body, allocate a fixed-size [Buffer](native_services_buffer.md) and repeat read_into while the result is positive. Each read advances the cursor. Errors leave the output size unchanged. For headers or lines, -6 means insufficient space.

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

Runnable file: [http_buffer_get.mika](../../examples/native/http_buffer_get.mika). Prints `200`, `5`, `hello`.

## Projects with direct Rust imports

`import {HttpRequest} from @http` also works with `syntax = "rust"`. Add the engine to `properties.kson`: `mikasa-http = { path = "../mikasa/crates/mikasa-http" }`.

### Methods with direct Rust imports

Generated Rust uses byte slices in place of [Buffer](native_services_buffer.md). Dropping a response closes it. Use `Option` to distinguish missing values from empty ones.

| Method | Behavior |
|---|---|
| HttpRequest.bodyBytes(data) | Move bytes into the body without an explicit copy. |
| HttpRequest.sendLines(cancel, line) | Invoke line for each line. Return false or set the cancellation flag to stop. |
| HttpRequest.download(path, progress) | Report bytes saved and optional total length. Return false to cancel. |
| HttpResponse.bytes() | Borrow the entire body without moving the cursor. |
| HttpResponse.intoBytes() | Consume the response and return a byte vector. |
| HttpResponse.text() | Decode UTF-8 and replace invalid sequences. |
| HttpResponse.header_bytes(name, occurrence) | Read the original bytes at a zero-based header index. |
| HttpResponse.headerRecords() | Return a vector of all binary header records. |

### HttpStream

In direct Rust imports, start() returns an HttpStream. Drop it to cancel pending work.

| Method | Behavior |
|---|---|
| wait(milliseconds) | Wait for progress and return 0, 1, 2 or a negative error. |
| protocol() | Return the negotiated version or the transfer error. |
| status() | Wait for the HTTP status or a transport error. |
| ok() | Check for HTTP status 200 through 299. |
| read_into(output) | Read one chunk into the output slice and return the byte count. |
| nextLine() | Return the next line without its terminator or None at end. |
| length() | Return the advertised length or None. |
| header(name) | Return the first value if present and valid UTF-8. |
| header_bytes(name, occurrence) | Return raw bytes for a zero-based occurrence. |
| headerRecords() | Serialize all headers, including duplicates. |
| final_url() | Wait for headers and return the effective URL. |
| finish() | Consume the stream and collect unread bytes in a response. |

## HTTP/1.1 server (Native AOT with services)

```mika
import { HttpServer, ServerRequest } from @http
func main() {
    server = HttpServer::listen("127.0.0.1:8080")
    if !server.valid() { println(server.status()); return }
    req = server.accept(10000)
    if req.valid() {
        println(req.target())
        status = req.respond_text(200,"text/plain","Hello",1000)
        println(status)
    }
    _closed = server.close()
}
```

The same server classes are available in Astra VM, owned VM, and the service-backed
Native AOT profile (no Rust transpilation). Build with `astra native-services main.mika`.
See the [loopback test](../../examples/native/http_server.mika) for a complete
client/server exchange in one process. Feature-enabled JIT is covered by the same test
when enabled; generated Rust and direct Rust imports do not implement these classes.

## HttpServer

| Method | Returns | Behavior |
|---|---|---|
| HttpServer::listen(address: &str) | [HttpServer](#httpserver) | Bind a numeric IPv4 or IPv6 address and port. Use 127.0.0.1:0 for a free local port. |
| HttpServer::listen_https(address: &str, config: TlsConfig) | [HttpServer](#httpserver) | Bind HTTPS over TCP with h2 and http/1.1 ALPN. The config may then be closed. |
| HttpServer::listen_http3(address: &str, config: TlsConfig) | [HttpServer](#httpserver) | Bind HTTP/3 over UDP with QUIC and TLS 1.3. Requires a server configuration. |
| status() | int | Return 0 for an open listener or a negative bind or handle error. |
| valid() | bool | Check that the listener is open before accepting connections. |
| address() | str | Return the actual socket address, including the assigned port. |
| accept(timeout_ms: int) | [ServerRequest](#serverrequest) | Wait for a complete request. The deadline includes connection, headers and body. Check status() for -4 on timeout. |
| close() | int | Stop accepting connections and release the listener. Close accepted requests separately. |

## ServerRequest

| Method | Returns | Behavior |
|---|---|---|
| status() | int | Return 0 for a live exchange, a negative accept error or -2 after consumption. |
| valid() | bool | Check that the request can still be read or answered. |
| protocol() | int | Incoming HTTP version 1, 2 or 3. Returns -2 after responding or closing. |
| method() | str | Return the HTTP verb, for example GET or POST. |
| target() | str | Return the path and optional query string, for example /items?page=2. |
| body_length() | int | Return the buffered request size in bytes. Use it to size the destination. |
| body_into(output: [Buffer](native_services_buffer.md)) | int | Copy the entire body and trim the output. Return bytes copied or -6 without a partial write. |
| header_into(name: &str, occurrence: int, output: [Buffer](native_services_buffer.md)) | int | Copy a case-insensitive header by zero-based occurrence. Return bytes copied, -15 if missing or -6 if too small. |
| respond(status: int, content_type: &str, body: [Buffer](native_services_buffer.md), timeout_ms: int) | int | Send binary content and consume the exchange. Status must be 200–599. Use an empty body for 204, 205 and 304. HEAD omits the body. |
| respond_text(status: int, content_type: &str, body: &str, timeout_ms: int) | int | Send UTF-8 text under the same rules as respond. The media type must contain 1–256 printable ASCII bytes. |
| close() | int | Discard an unanswered request and release the connection. A second close returns -2. |

### Server limits

The following framing restrictions apply to listen, the plain HTTP/1.1 server.

Validation errors before sending leave the request open. A write attempt consumes it even on failure.

- Each exchange is one HTTP/1.1 request with an origin-form target. Up to 16 KiB headers,
  64 header fields, 1 MiB body, and 32 total handles; timeouts 1–60,000 ms. Negative
  statuses: -2 stale/wrong kind, -3 bad argument, -4 timeout, -5 I/O, -6 buffer too small,
  -11 limit, -13 malformed framing, -15 missing header. No partial destination write
  on insufficient capacity. The parser rejects duplicate Content-Length, Transfer-Encoding,
  Expect, upgrade, missing Host, non-CRLF and absolute-form requests.

## HTTP/2, HTTP/3 and QUERY

Use `protocol(0)` to negotiate HTTP/1.1 or HTTP/2 automatically over HTTPS. Select `1` for HTTP/1.1, `2` to require HTTP/2 (prior knowledge on cleartext HTTP), or `3` for HTTP/3 over QUIC with TLS 1.3 and ALPN h3. Check the result before sending. Invalid selections leave the previous setting unchanged. The response reports the received protocol. HTTP/3 requires an https URL and a reachable UDP port.

The client reuses a QUIC connection for the same origin and TLS settings. Call `compressed()` to accept gzip. The cap set with `limit(bytes)` applies after decompression. Set `redirects(n)` to follow up to n HTTPS redirects. Switching origins requires `cross_origin()`. The client removes Authorization and Cookie on an origin change. Avoid secrets in custom headers.

For an HTTP/3 proxy, set `proxy("socks5://127.0.0.1:1080")` to a service supporting unauthenticated UDP ASSOCIATE. The proxy resolves the destination. The client verifies the original server certificate. QUIC rejects ordinary HTTP proxies, automatic proxy selection and CONNECT tunnels with -3. Failure never causes a direct connection around the proxy.

The [QUERY method](https://www.rfc-editor.org/rfc/rfc10008.html) carries a query in the request body. The server chooses the format and may advertise supported types with Accept-Query. Use `query_request` for the verb and `query` to add a URL parameter. This example needs a JSON endpoint with a trusted certificate.

```mika
import { HttpRequest, HttpResponse } from @http
func main() {
    req = HttpRequest::query_request("https://api.example.com/search")
    if req.protocol(2) != 0 { req.close(); return }
    req.query("lang","pt")
    req.json("{\"active\":true}")
    result = req.send()
    println(result.status())
    println(result.protocol())
    result.close()
    _closed = req.close()
}
```

## Local HTTPS server

Save the program below as `https_server.mika`. [TlsConfig](native-tls-classes.md) loads a leaf-first PEM certificate chain and matching private key. This example accepts files smaller than 64 KiB. For local testing, generate a temporary pair in an empty directory. Restrict access to the key and keep it outside source control.

```sh
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj "/CN=localhost" -addext "subjectAltName=DNS:localhost,IP:127.0.0.1" -keyout key.pem -out chain.pem
mikasa run --services https_server.mika
```

```mika
import { HttpServer, ServerRequest } from @http
import { TlsConfig } from @tls
import { Buffer } from @buffer
import { File } from @io

func Buffer load_bytes(path: &str) {
    data = Buffer::alloc(65536)
    file = File::open_read(path)
    if !file.valid() { data.free(); return data }
    mut used = 0
    mut n = 1
    while n > 0 && used < data.length() {
        n = file.read_into_at(data,used,data.length()-used)
        if n > 0 { used += n }
    }
    file.close()
    if n < 0 || used == data.length() { data.free(); return data }
    data.truncate(used)
    return data
}

func main() {
    chain = load_bytes("chain.pem")
    key = load_bytes("key.pem")
    if !chain.valid() || !key.valid() { println("Cannot read TLS files"); return }
    config = TlsConfig::server_pem(chain,key)
    key.fill(0)
    key.free()
    chain.free()
    if !config.valid() { println(config.status()); return }
    server = HttpServer::listen_https("127.0.0.1:8443",config)
    config.close()
    if !server.valid() { println(server.status()); return }
    println(server.address())
    mut serving = true
    while serving {
        req = server.accept(30000)
        if !req.valid() { serving = false }
        else {
            println(req.method())
            println(req.protocol())
            if req.target() == "/hello" {
                _sent = req.respond_text(200,"text/plain","Hello, Mikasa!",5000)
            } else {
                _missing = req.respond_text(404,"text/plain","Unknown path",5000)
            }
        }
    }
    _closed = server.close()
}
```

From another terminal in the same directory, send a request before the 30-second idle timeout. Your curl build must support the selected protocol.

```sh
curl --http2 --cacert chain.pem https://127.0.0.1:8443/hello
curl --http1.1 --head --cacert chain.pem https://127.0.0.1:8443/hello
```

For HTTP/3, replace `listen_https` with `listen_http3`, restart the server and run `curl --http3-only --cacert chain.pem https://127.0.0.1:8443/hello`. Separate TCP and UDP listeners can use the same port number. The program prints the method and protocol for each request. HEAD responses omit the body. In production use a certificate chain issued for the service hostname.

Both secure listeners allow up to 32 concurrent connections per server and 32 queued requests. Connections expire after 60 seconds. Each accept call retrieves one request. Sending a response consumes its handle and queues it for asynchronous delivery. Success confirms local handoff. The client can disconnect before reading the data.
