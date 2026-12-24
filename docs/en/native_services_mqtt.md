# Native MQTT: MQTT 3.1.1 client

[Português (Brasil)](../pt-br/native_services_mqtt.md)

Import `@mqtt` (also available as `mqtt`) for real MQTT 3.1.1 messaging over TCP or TLS. The shared host runtime uses [rumqttc 0.25.1](https://docs.rs/rumqttc/0.25.1/rumqttc/) and rustls. Use it for publishing binary telemetry, subscribing to topics and receiving broker notifications. It connects to an actual broker; it is not a simulated transport.

## Object-oriented API (recommended)

`MqttClient::connect(host: &str, port: int, client_id: &str, use_tls: bool, timeout_ms: int) -> MqttClient` creates an independent anonymous MQTT 3.1.1 session. Use distinct MQTT client IDs when connecting multiple instances to one broker. With TLS, public roots and hostname verification are enabled. Use the original raw connection descriptor for credentials, custom CA and custom keepalive.

| Method | Result |
| --- | --- |
| `status() -> int` | 1 last-known connected, 0 disconnected, negative constructor/handle error |
| `valid() -> bool` | True for an existing session, even disconnected |
| `connected() -> bool` | Last-known connected state (not a network probe) |
| `endpointHost() -> str` / `endpointPort() -> int` | Configured broker host and port, not resolved socket endpoints; host is empty if construction failed or session closed |
| `subscribe(topic: &str, qos: int) -> int` | 1 after SUBACK |
| `unsubscribe(topic: &str) -> int` | 1 after UNSUBACK |
| `publish(topic: &str, text: &str, qos: int, retain: bool) -> int` | 1 after QoS-dependent completion |
| `publishBuffer(topic: &str, payload: Buffer, qos: int, retain: bool) -> int` | Same with binary payload |
| `receiveInto(output: Buffer, timeout_ms: int) -> MqttReceived` | Positive total packet bytes, 0 idle, negative error |
| `ping() -> int` | 1 after PINGRESP |
| `disconnect() -> int` | 1; keeps handle for reconnect |
| `reconnect() -> int` | 1; reconnects and restores acknowledged subscriptions |
| `close() -> int` | 1; releases session and invalidates all aliases |

`MqttReceived` contains `status: int`, `topic_len: int`, `payload_len: int`, `qos: int`, `retained: bool`. On positive status, the supplied Buffer contains the same 32-byte little-endian header as the raw poll, followed by topic and payload; the helper truncates output to exactly the bytes received. Derive payload using `output.slice(32 + received.topic_len, received.status)` and free that new Buffer after use. Zero or negative status leaves the Buffer unchanged; -6 retains the pending message for retry. Allocate fresh capacity for larger future packets. Returned metadata is zero/false on idle or error.

Copies alias a session; they do not reconnect or allocate new resources. Explicit `close()` on any alias invalidates its siblings, but not separately constructed clients. Runtime teardown is the final cleanup, not per-object RAII. Poll regularly for keepalive. Use `ping()` for actual broker responsiveness.

Runnable example with multiple independent instances: [`mqtt_classes.mika`](../../examples/native/mqtt_classes.mika). Start a trusted local test broker on 127.0.0.1:18883 first.

```sh
astra run examples/native/mqtt_classes.mika
astra run --owned examples/native/mqtt_classes.mika
astra jit examples/native/mqtt_classes.mika
astra native-services examples/native/mqtt_classes.mika
```

## Supported backends and execution

The same checked API is available in the Astra VM, owned VM, optional Cranelift JIT and service-backed x86-64 AOT. Service-backed AOT emits real PE/ELF machine code and uses the companion runtime to own the sockets. It is not standalone freestanding AOT; the companion is necessary and no Rust transpilation is involved. These are unrestricted host network operations for trusted programs; the guarded sandbox does not expose them.

See the [shared native services guide](native-services.md) for the 1 MiB checked byte bank, execution and capability model. All offsets and lengths are bytes, not Unicode character counts. Use `@buffer` to write text, raw bytes and signed little-endian 64-bit integers. Each MQTT handle belongs to this library and this execution only; close it when finished.

## Complete function reference

All arguments and results are Mikasa `int` (signed 64-bit). Success is described per function: do not treat every zero result as an error. Negative results are failures; see the table below. The opcode column identifies the underlying shared runtime operation, not an extra argument in these public functions.

| Function and signature | Op | Meaning and successful return |
| --- | ---: | --- |
| `mqtt_connect(descriptor: int) -> int` | 300 | Positive session handle after a successful CONNACK; descriptor is 112 bytes. |
| `mqtt_disconnect(handle: int) -> int` | 301 | Sends DISCONNECT and closes the socket, retaining handle; returns 1. |
| `mqtt_subscribe(handle: int, topic: int, length: int, qos: int) -> int` | 302 | SUBSCRIBE with filter bytes at topic offset; returns broker-granted QoS 0, 1 or 2 after SUBACK. |
| `mqtt_unsubscribe(handle: int, topic: int, length: int) -> int` | 303 | Removes subscription to the filter at topic offset; returns 1 after UNSUBACK. |
| `mqtt_publish(handle: int, descriptor: int) -> int` | 304 | Publishes using 48-byte descriptor; returns 1 after the QoS-specific completion. |
| `mqtt_poll(handle: int, offset: int, capacity: int, timeout_ms: int) -> int` | 305 | Writes one complete received message; positive total byte count or 0 if idle timeout. |
| `mqtt_ping(handle: int) -> int` | 306 | Sends PINGREQ or waits for an outstanding keepalive ping; returns 1 after PINGRESP. |
| `mqtt_reconnect(handle: int) -> int` | 307 | Creates a fresh connection and restores previously acknowledged subscriptions; returns 1. |
| `mqtt_status(handle: int) -> int` | 308 | Last-known state: 1 connected or 0 disconnected, not a network probe. |
| `mqtt_close(handle: int) -> int` | 309 | Attempts DISCONNECT, releases resources and invalidates handle; returns 1. |

## Connection descriptor

Write 14 signed little-endian i64 words (112 bytes) into the byte bank with `buffer_write_i64(base + byte_offset, value)`. Pass `base` to `mqtt_connect`. All strings are MQTT UTF-8; the host and client ID must not be empty.

| Word | Byte offset | Value |
| --- | ---: | --- |
| 0 | 0 | Host text offset |
| 1 | 8 | Host byte length |
| 2 | 16 | TCP port, 1 to 65535 |
| 3 | 24 | Client ID text offset |
| 4 | 32 | Client ID byte length |
| 5 | 40 | Transport: 0 = plain TCP, 1 = verified TLS |
| 6 | 48 | Username text offset |
| 7 | 56 | Username byte length (0 for anonymous) |
| 8 | 64 | Password text offset |
| 9 | 72 | Password byte length (requires username when nonempty) |
| 10 | 80 | Operation timeout in milliseconds, 1 to 60000 |
| 11 | 88 | MQTT keepalive in seconds, 1 to 65535 |
| 12 | 96 | Optional custom CA DER certificate offset |
| 13 | 104 | CA DER byte length (0 = bundled public roots in TLS mode) |

When TLS is enabled, rustls always verifies certificate chain and hostname or IP identity. A nonempty custom DER CA replaces the bundled WebPKI public roots for that session. There is no insecure option and no automatic plaintext downgrade. Plain TCP requires empty CA fields. Never send credentials over untrusted plaintext connections.

## Topics, publishing and QoS

Publish topic names must be nonempty and may not contain wildcard characters. Subscription filters allow `+` for one level and `#` for all remaining levels, subject to MQTT topic-level rules. Payloads are bytes and may include NUL or non-UTF-8 data.

A publish descriptor contains 6 signed little-endian i64 words (48 bytes).

| Word | Byte offset | Value |
| --- | ---: | --- |
| 0 | 0 | Topic UTF-8 offset |
| 1 | 8 | Topic byte length |
| 2 | 16 | Payload offset |
| 3 | 24 | Payload byte length |
| 4 | 32 | QoS: 0, 1 or 2 |
| 5 | 40 | Retain: 0 = no, 1 = yes |

| QoS | Meaning | Completion of `mqtt_publish` |
| --- | --- | --- |
| 0 | At most once | Network write; does not prove broker delivery. |
| 1 | At least once | Broker PUBACK; duplicates are possible. |
| 2 | Exactly once in MQTT protocol exchange | PUBREC/PUBREL/PUBCOMP handshake. |

A failed or timed-out publication is not proof that the broker received nothing. Set retain when the broker should retain the last publication for the topic.

## Receiving binary messages

Call `mqtt_poll(handle, out, capacity, timeout_ms)` with 1 to 60000 milliseconds. The output is a 32-byte header of four little-endian i64 values followed by topic and payload bytes. Check the result before reading.

| Offset relative to out | Contents |
| --- | --- |
| 0 | Topic byte length |
| 8 | Payload byte length |
| 16 | Received QoS |
| 24 | Retained flag (0 or 1) |
| 32 | Exact UTF-8 topic, without a NUL terminator |
| 32 + topic length | Exact binary payload |

The positive return is the total bytes written, including the header. A successful idle poll returns 0. If capacity is insufficient (-6), the unread publication stays in the queue; retry with a larger buffer.

## Connection lifecycle and limits

Connect, subscribe, publish/poll as needed, unsubscribe, then disconnect and close. The client uses MQTT clean sessions. After connection loss, `mqtt_reconnect` establishes a new session and restores previously acknowledged subscriptions within one operation deadline. It does not automatically replay publications with unknown outcomes. Automatic keepalive progresses only during polling or commands; there is no background worker. Poll often enough for the configured keepalive. Use ping for actual broker responsiveness instead of relying on last-known status.

Limits: 16 live session handles, 64 acknowledged subscriptions per session, 32 unread buffered publications per session and up to 256 KiB per MQTT packet. Handle IDs increase and are never reused. Receive-queue overflow disconnects instead of silently replacing older publications. MQTT 5, WebSocket transport, mutual TLS/client certificate authentication, transparent offline queues and persistent broker sessions are not provided by this API.

## Error codes

| Result | Meaning |
| ---: | --- |
| -1 | Malformed argument, UTF-8, topic/filter, bank bounds, flags or CA |
| -2 | Unknown or closed session handle |
| -3 | Connection or command timeout; command outcome may be unknown |
| -4 | Network, MQTT protocol or TLS error |
| -5 | Broker refused connection or subscription |
| -6 | Resource/packet/output capacity exhausted |
| -7 | Disconnected session |

Invalid opcodes outside 300 to 309 are runtime errors. The protocol operations use four scalar arguments internally; unused slots must be zero. Public wrappers supply those slots. Errors do not print credentials or payloads.

## Runnable local example

Start a trusted local Mosquitto test broker, with anonymous connections enabled **only on loopback** at 127.0.0.1:18883. Then run the [checked-in service_mqtt_loopback.mika](../../examples/native/service_mqtt_loopback.mika). It connects to the local broker, subscribes at QoS 1, sends binary payload bytes 0, 255 and 65, checks the received header and bytes, pings, unsubscribes and closes the handle.

```mika
// Local integration fixture: start a trusted test MQTT broker on 127.0.0.1:18883.
// No production broker or credentials are used.
import { buffer_write_text, buffer_write_i64, buffer_read_i64, buffer_set, buffer_get } from @buffer
import { mqtt_connect, mqtt_subscribe, mqtt_publish, mqtt_poll, mqtt_ping, mqtt_unsubscribe, mqtt_disconnect, mqtt_close } from @mqtt

func main() {
    host_len = buffer_write_text(0,"127.0.0.1")
    id_len = buffer_write_text(64,"mikasa-native-parity")
    topic_len = buffer_write_text(128,"mikasa/test/parity")
    buffer_write_i64(256,0)
    buffer_write_i64(264,host_len)
    buffer_write_i64(272,18883)
    buffer_write_i64(280,64)
    buffer_write_i64(288,id_len)
    buffer_write_i64(296,0)
    buffer_write_i64(304,0)
    buffer_write_i64(312,0)
    buffer_write_i64(320,0)
    buffer_write_i64(328,0)
    buffer_write_i64(336,5000)
    buffer_write_i64(344,10)
    buffer_write_i64(352,0)
    buffer_write_i64(360,0)
    handle = mqtt_connect(256)
    println(handle > 0)
    if handle > 0 {
        println(mqtt_subscribe(handle,128,topic_len,1) == 1)
        buffer_set(512,0)
        buffer_set(513,255)
        buffer_set(514,65)
        buffer_write_i64(384,128)
        buffer_write_i64(392,topic_len)
        buffer_write_i64(400,512)
        buffer_write_i64(408,3)
        buffer_write_i64(416,1)
        buffer_write_i64(424,0)
        println(mqtt_publish(handle,384) == 1)
        size = mqtt_poll(handle,1024,256,5000)
        println(size == 32 + topic_len + 3)
        println(buffer_read_i64(1032))
        println(buffer_get(1056 + topic_len))
        println(buffer_get(1057 + topic_len))
        println(buffer_get(1058 + topic_len))
        println(mqtt_ping(handle) == 1)
        println(mqtt_unsubscribe(handle,128,topic_len) == 1)
        println(mqtt_disconnect(handle) == 1)
        println(mqtt_close(handle) == 1)
    }
}
```

Run from the repository root. The JIT command requires an Astra build with the jit feature.

```sh
astra run examples/native/service_mqtt_loopback.mika
astra run --owned examples/native/service_mqtt_loopback.mika
astra jit examples/native/service_mqtt_loopback.mika
astra native-services examples/native/service_mqtt_loopback.mika
```

The checks print `true` on success, the payload length `3`, and the original bytes `0`, `255`, `65`.

## Runtime verification

The native MQTT tests in `crates/astra-vm/tests/native_mqtt.rs` cover malformed offsets, handles and CA, a local peer withholding CONNACK and an unauthorized CONNACK. Optional tests use a real local broker for all three QoS levels, binary roundtrip, buffer retry, ping, reconnect, unsubscribe and handle closure. The TLS fixture additionally checks a valid local CA/server identity and rejects incorrect hostname and untrusted CA. The loopback example exercises the common VM, JIT and AOT path. No external broker or production credentials are required.

To run the real broker tests, set `MIKASA_MQTT_PORT=18883` for plain MQTT. For TLS set `MIKASA_MQTT_TLS_PORT=18884` and `MIKASA_MQTT_CA_DER` to your test CA DER certificate path. Configure the test server certificate for DNS SAN localhost (without IP SAN); the test deliberately checks rejection at 127.0.0.1. Run the ignored tests with one test thread:

```sh
cargo test --locked -p astra-vm --test @mqtt
cargo test --locked -p astra-vm --test @mqtt local_broker -- --ignored --test-threads=1
cargo test --locked -p astra-vm --test @mqtt local_tls_broker -- --ignored --test-threads=1
```

## High-level API

These helpers use text or managed objects from [@buffer](native_services_buffer.md), without manually choosing global offsets. Handles and status codes follow the same low-level contract.

- `mqtt_connect_to(host: &str, port: int, client_id: &str, use_tls: bool, timeout_ms: int) -> int`
- `mqtt_subscribe_topic(handle: int, topic: &str, qos: int) -> int`
- `mqtt_unsubscribe_topic(handle: int, topic: &str) -> int`
- `mqtt_publish_buffer(handle: int, topic: &str, payload: Buffer, qos: int, retain: bool) -> int`
- `mqtt_poll_into(handle: int, data: Buffer, timeout_ms: int) -> int`
