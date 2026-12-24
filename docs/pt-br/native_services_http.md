# Shared unrestricted HTTP(S) client service ABI

[English](../en/native_services_http.md)

Referência técnica do ABI compartilhado pelo VM, JIT e AOT hospedado. Consulte o [guia em português](native-services.md) para execução, banco binário, limites e exemplos; os identificadores e descritores abaixo são mantidos iguais ao contrato do runtime.

The common service dispatches operations 650..699 to a real synchronous
reqwest HTTP(S) client using an internal Tokio runtime. It uses the existing
rustls ring provider with bundled WebPKI roots and permits explicitly supplied
DER CA certificates. TLS identity, chain and validity verification are always
enabled. Requests can reach any authorized HTTP(S) destination; this service
must be exposed only on the unrestricted network capability route. It does
not modify or replace Astra's separately guarded origin-restricted HTTP API.

A request configuration and response have opaque positive handles in the
HTTP table (separate from TLS stream handles). Close releases a handle and IDs
are never reused. At most 32 HTTP handles can be open. Each send builds a
fresh client; no persistent connection pool or ambient OS proxy is used.
Response status is returned as data even for HTTP 4xx/5xx. Invalid byte-bank
ranges trap before access. Data, headers and bodies may be binary.

| Op | Operation | Arguments a,b,c,d | Successful result |
|---:|---|---|---|
| 650 | New request | method offset,size,URL offset,size | request handle |
| 651 | Append header | request,name offset,size,value descriptor offset | 0 |
| 652 | Set/replace body | request,data offset,size,0 | 0 |
| 653 | Set timeout | request,timeout ms,0,0 | 0 |
| 654 | Set redirect limit | request,max redirects,0,0 | 0 |
| 655 | Send | request,0,0,0 | response handle |
| 656 | Response status | response,0,0,0 | HTTP status code |
| 657 | Response headers | response,out offset,capacity,0 | serialized header byte count |
| 658 | Read response body | response,out offset,capacity,0 | byte count, 0 EOF or empty request |
| 659 | Close | request/response,0,0,0 | 0 |
| 660 | Add CA root | request,DER offset,size,0 | 0 |
| 661 | Final response URL | response,out offset,capacity,0 | URL byte count |
| 662 | Response body length | response,0,0,0 | bytes |

The 651 value descriptor contains two little-endian i64 fields (value offset,
value length), occupying 16 bytes. Header names and values use the standard
HTTP parser. Duplicate headers are appended, not silently lost. The client
controls Host, Content-Length, Transfer-Encoding, Connection, Upgrade, TE,
Trailer, Keep-Alive and proxy headers; these framing/connection headers
cannot be supplied by the caller. Response header serialization is a stream
of records, each containing u16 name byte length (little-endian), u32 value
byte length (little-endian), then name and raw value bytes. No NUL is appended.

Methods are validated HTTP tokens (up to 32 bytes); URLs are validated
HTTP/HTTPS URLs (up to 4 KiB) without fragments, embedded credentials,
whitespace or invalid ports. Sending a request leaves its configuration
reusable. Method and body semantics follow reqwest/HTTP. The client does not
perform automatic retries or decompression; compressed HTTP entity bytes
are returned as received. Response headers, body and final URL are retained
until the response handle is closed. Body reads advance a cursor; headers
and final URL may be reread and are copied only if the full output fits.

Default whole-request timeout is 30 seconds, with an allowed range of
1..86,400,000 ms (never infinite). It covers connection establishment,
redirect requests and full body download. Redirects are disabled by default
(3xx responses are returned as-is). Opt in to 1..10 redirects; all redirects
must remain at the exact original origin, preventing custom authorization
headers from leaking across origins and preventing HTTPS downgrade. A
disallowed or excessive redirect fails explicitly. A client may make a new
direct request to another authorized destination instead.

Request body limit: 1 MiB. Response body limit: 8 MiB per response, 32 MiB
total retained response bodies. Oversized bodies fail rather than being
silently truncated (including chunked responses). Up to 64 request headers,
64 KiB serialized header bytes, 256-byte header names and 8 KiB values.
Additional CA roots use DER, with a maximum total of 512 anchors.

Error codes: -1 other OS/runtime failure, -2 bad handle or type, -3 invalid
input, -4 timeout, -6 buffer/body too small or oversized body, -7 refused,
-8 address unavailable/in use, -9 disconnected, -10 permission denied,
-11 resource limit, -12 TLS verification/protocol failure, -13 other HTTP
transport/protocol error, -14 invalid or excessive redirect. On error no
response handle is minted.

Tests use real local servers, including a rustls HTTPS server with a private
TEST-ONLY CA and IP SAN. They exercise binary POST, custom and duplicate
headers, 201 and 404 status responses, bounded same-origin redirects,
rejected cross-origin redirects, body-size and time limits, and rejection
of untrusted HTTPS certificates before success with the explicit CA.

Limitations: HTTP/1.1 with the repository's existing dependency features,
no general HTTP server, HTTP/2 or HTTP/3 claim, proxy configuration, cookie
jar, streaming upload/callback body, WebSocket/tunnel upgrade, mutual TLS,
or transparent compression. Low-level TLS and TCP services can support other
protocol implementations when needed.
