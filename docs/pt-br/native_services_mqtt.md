# Native MQTT services (MQTT 3.1.1)

[English](../en/native_services_mqtt.md)

Referência técnica do ABI compartilhado pelo VM, JIT e AOT hospedado. Consulte o [guia em português](native-services.md) para execução, banco binário, limites e exemplos; os identificadores e descritores abaixo são mantidos iguais ao contrato do runtime.

Astra's native service runtime uses the real [rumqttc 0.25.1](https://docs.rs/rumqttc/0.25.1/rumqttc/) MQTT client. The same operation dispatcher is intended for the native service bridge across VM, JIT and AOT; the bridge is required in AOT, rather than embedding a new MQTT protocol implementation in the generated machine code.

Each invocation has four signed 64-bit scalar arguments and a caller-owned byte bank. All offsets are nonnegative, lengths are byte counts and must fit inside the bank. All descriptor words are signed 64-bit **little-endian** values written to the byte bank; unused argument slots must be zero. Strings are checked MQTT UTF-8 and payloads are uninterpreted bytes (including NUL and non-UTF-8).

| Op | Arguments | Successful result |
| --- | --- | --- |
| 300 connect | configOffset, 0, 0, 0 | Positive session handle after a successful CONNACK |
| 301 disconnect | handle, 0, 0, 0 | 1 after sending DISCONNECT and closing socket (handle retained) |
| 302 subscribe | handle, filterOffset, filterLength, QoS | Broker-granted QoS 0, 1 or 2 after SUBACK |
| 303 unsubscribe | handle, filterOffset, filterLength, 0 | 1 after UNSUBACK |
| 304 publish | handle, publishDescriptorOffset, 0, 0 | 1 after network write (QoS 0), PUBACK (QoS 1), or PUBCOMP (QoS 2) |
| 305 poll | handle, outOffset, outCapacity, timeoutMs | 0 when no message; positive number of bytes written for a binary publication |
| 306 ping | handle, 0, 0, 0 | 1 after actual PINGRESP |
| 307 reconnect | handle, 0, 0, 0 | 1 after fresh CONNACK and re-subscribing all acknowledged filters |
| 308 status | handle, 0, 0, 0 | 1 if last-known connected, 0 otherwise |
| 309 close | handle, 0, 0, 0 | 1 after releasing resources and invalidating handle; attempts DISCONNECT |

## Connect descriptor (14 words, 112 bytes)

| Word | Meaning |
| --- | --- |
| 0, 1 | Host UTF-8 offset, length (nonempty) |
| 2 | TCP port, 1â€“65535 |
| 3, 4 | Nonempty client ID offset, length |
| 5 | Transport: 0 plain TCP, 1 validated TLS |
| 6, 7 | Username offset, length (zero length for no credentials) |
| 8, 9 | Password UTF-8 offset, length (requires username when nonempty) |
| 10 | Whole operation timeout in milliseconds, 1â€“60000 |
| 11 | MQTT keepalive seconds, 1â€“65535 |
| 12, 13 | Optional custom CA certificate DER offset, length; length 0 uses WebPKI public roots when TLS is on |

TLS uses rustls with hostname/IP verification and certificate-chain validation. There is no insecure/skip-verification option. A nonempty custom CA is a trust-root replacement, not an additional public root; it must be DER. Plain TCP requires empty CA. Do not send credentials over untrusted plain TCP.

## Publish descriptor (6 words, 48 bytes)

Topic offset, topic length, payload offset, payload length, QoS (0/1/2), retain (0/1). The topic must be nonempty and cannot contain subscription wildcards. Subscription and unsubscription filters support MQTT # and + according to their level rules.

## Poll output

Four little-endian i64 words: topic length, payload length, received QoS, retained flag; then raw UTF-8 topic bytes, then exact payload bytes. The returned byte count includes the 32-byte header. If the caller buffer is insufficient, the publication remains at the head of the queue; retry with capacity sufficient for header and body. A timeout of 1â€“60000 ms is accepted. Polling an idle but connected session returns 0 at the timeout, not an error.

## Expected failures

| Code | Meaning |
| --- | --- |
| -1 | Malformed argument, UTF-8, filter, bounds, flags, or CA |
| -2 | Invalid or already closed handle |
| -3 | Connection or command timed out; command outcome may be unknown |
| -4 | MQTT/network/TLS error |
| -5 | Broker refused connection or rejected subscription |
| -6 | Session/message/packet/output capacity exhausted |
| -7 | Disconnected session |

Unsupported opcode outside 300â€“309 is a bridge error. No error path prints credentials, tokens or payloads.

## Limits and semantics

- Up to 16 live session handles, 64 acknowledged subscriptions per session, 32 unread buffered publications per session, and 256 KiB MQTT packet limit. Handles monotonically increase and are not reused. Overflowing the received-message queue disconnects instead of silently dropping old publications.
- MQTT clean sessions. Reconnect explicitly creates a new connection and restores previously acknowledged subscriptions within a single operation deadline. The client does not promise persistence of broker sessions or replay of an indeterminate publication after a transport error.
- Auto keepalive runs when the caller drives the session (poll or command); this synchronous service does not spawn background workers. Continue polling idle clients before their keepalive expires. Status is last-known state, not a fresh probe; ping verifies responsiveness.
- QoS 0 means write completion, not a broker delivery acknowledgement. QoS 1 may redeliver under MQTT semantics; QoS 2 runs the PUBREC/PUBREL/PUBCOMP exchange. A failed/timeout operation is not a proof that a peer received nothing. Retained messages, wildcard subscriptions, binary payloads and username/password authentication use the actual MQTT client.
- MQTT 5, transparent offline queues, persistent broker sessions, WebSocket transport and client-certificate authentication are not implemented by these operations.

## Local runtime tests (no remote broker)

Tests are in crates/astra-vm/tests/native_mqtt.rs. The default suite checks invalid offsets/handles/CA and a bounded timeout from a local TCP peer that withholds CONNACK, and an explicit unauthorized CONNACK rejection. The ignored tests use a locally configured Mosquitto:

- Plain broker: bind 127.0.0.1 port 18883, allow anonymous connections; set MIKASA_MQTT_PORT=18883; run cargo test --locked -p astra-vm --test native_mqtt local_broker -- --ignored.
- TLS broker: bind 127.0.0.1 port 18884, server cert DNS SAN localhost signed by a test CA (do not include IP SAN); set MIKASA_MQTT_TLS_PORT=18884 and MIKASA_MQTT_CA_DER to the CA DER file; run cargo test --locked -p astra-vm --test native_mqtt local_tls_broker -- --ignored.

Both exercise exact binary payload round-trips at QoS 0/1/2, broker ACKs, ping, reconnect/subscription restoration, unsubscribe, insufficient output capacity and handle closure. TLS additionally verifies rejection of a wrong hostname and an untrusted CA. Tests share fixed client IDs, so run with one test thread.
