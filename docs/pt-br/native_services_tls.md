# Shared TLS network service ABI

[English](../en/native_services_tls.md)

Referência técnica do ABI compartilhado pelo VM, JIT e AOT hospedado. Consulte o [guia em português](native-services.md) para execução, banco binário, limites e exemplos; os identificadores e descritores abaixo são mantidos iguais ao contrato do runtime.

This module implements real TLS 1.2/1.3 streams over TCP using rustls 0.23
with the ring provider. It is an unrestricted network-capability service
for backend integration, independent from the separately guarded HTTP API.
It does not change the guarded HTTP policy or its origin restrictions.

A client uses bundled Mozilla/WebPKI trust anchors (op 600 with 1) or an
initially empty custom trust store (op 600 with 0, followed by op 601).
Additional DER CA certificates may be added explicitly. Every handshake
verifies the server certificate chain, validity dates and the supplied DNS
name or IP SAN. There is no insecure verification mode, accept-all callback,
or automatic trust of a server-provided certificate. The server endpoint
(host:port) and identity to verify are distinct inputs so that a caller can
connect to a numeric address while validating the actual DNS certificate
identity. TLS server certificates and private keys are provided by the caller
as DER. TLS servers do not request client certificates (no mutual TLS).

Handles are opaque, positive, never reused, and owned by a runtime instance.
The combined table (client configurations, server configurations, listeners,
and TLS streams) has 1,024 entries. Close releases any handle. A listener
retains its server configuration snapshot even if the original configuration
handle is closed or changed. Invalid ranges trap before bank access. All
offsets/counts are checked signed i64 and address text is UTF-8, bounded to
1,024 bytes, without a terminating NUL.

## Operation table

All calls use op and four i64 arguments (unused arguments are zero).
Negative values are errors; nonnegative values are successful.

| Op | Operation | a,b,c,d | Result |
|---:|---|---|---|
| 600 | Create client config | bundled roots 0/1,0,0,0 | config handle |
| 601 | Add CA root | config,cert offset,cert size,0 | 0 |
| 602 | Create server config | leaf cert offset,size,key offset,size | config handle |
| 603 | Set ALPN config | config,list offset,size,0 | 0 |
| 604 | TLS connect | client config,addr offset,size,descriptor offset | stream handle |
| 605 | TLS listen | server config,addr offset,size,0 | listener handle |
| 606 | TLS accept | listener,timeout ms,0,0 | stream handle |
| 607 | TLS read | stream,out offset,capacity,0 | byte count, 0 on orderly EOF or empty request |
| 608 | TLS write | stream,data offset,size,0 | bytes written |
| 609 | Send TLS close_notify | stream,0,0,0 | 0 |
| 610 | Close handle | config/listener/stream,0,0,0 | 0 |
| 611 | Local address | listener/stream,out offset,capacity,0 | text byte count |
| 612 | Peer address | stream,out offset,capacity,0 | text byte count |
| 613 | Set read timeout | stream,timeout ms,0,0 | 0 |
| 614 | Set write timeout | stream,timeout ms,0,0 | 0 |
| 615 | Negotiated ALPN | stream,out offset,capacity,0 | protocol bytes (0 if none) |
| 616 | TLS version | stream,0,0,0 | numeric IANA wire version (0x0303/0x0304) |
| 617 | TLS cipher suite | stream,0,0,0 | numeric IANA cipher suite |
| 618 | Flush pending TLS output | stream,0,0,0 | 0 |
| 619 | Create server certificate chain config | chain offset,size,key offset,size | config handle |

The 604 descriptor is exactly 24 bytes: three little-endian signed 64-bit
fields (server name offset, server name length, timeout ms). Server names
must contain DNS or numeric IP identity, without a port or IPv6 brackets.
TCP endpoint address uses host:port (brackets for IPv6). A timeout of zero is
infinite; otherwise 1..86,400,000 ms. Connect shares its deadline across
resolved addresses and TLS handshake, although OS DNS itself can block.
Accept shares the deadline between waiting on the listener and handshake.
Successful connections are fully handshaken and have default 30-second
read/write timeouts. Socket read and write deadlines cover all TLS records
within one call. No asynchronous or concurrent stream access is implied.

ALPN input uses standard wire format: repeating one-byte nonzero length and
protocol bytes (4 KiB total, unique nonempty protocols). Zero total length
clears ALPN. DER certificates and PKCS#1/PKCS#8/SEC1 private keys are at most
64 KiB each. Op 619 accepts up to 16 certificates ordered leaf first, each
preceded by its four-byte little-endian unsigned length. The caller must
include required intermediates. The root table is limited to 512 roots.

TLS reads are partial and writes can return less than requested (at most
16 KiB per call); loop on the returned count. A failed write after accepting
plaintext has ambiguous delivery and poisons that connection; do not retry
the same data blindly. After a successful close_notify, further writes
are rejected, but reads are still permitted. Abrupt transport EOF without
close_notify is reported as TLS failure rather than clean EOF. Close drops the
OS transport even if no orderly shutdown was sent. Do not use the byte bank
as a secret vault: private key input remains caller-owned; clear it when no
longer needed.

Error codes: -1 other OS failure, -2 invalid handle/type, -3 invalid input,
-4 timeout, -6 insufficient output capacity, -7 connection refused,
-8 address unavailable/in use, -9 disconnected/reset or write closed,
-10 permission denied, -11 handle/root limit, -12 certificate validation or
other TLS protocol failure. Invalid bank ranges trap separately.

Tests use only local IPv4 and IPv6 loopback, a private TEST-ONLY CA and
localhost certificate with DNS/IP SANs and ALPN. The public fixture keys
are intentionally deterministic and are not real credentials. Tests exercise
binary data, orderly close, deadline enforcement, and rejection of incorrect
names, unknown roots, and expired certificates. No external host is contacted.

Limitations: no mutual TLS, key logging/export, OS certificate store integration,
custom revocation/OCSP policy, session cache control, nonblocking I/O or
TLS-over-existing-socket adoption. No QUIC or MQTT protocol is implemented
in this TLS stream module.
