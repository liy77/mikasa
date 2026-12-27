# @pubsub — TCP topic publish and subscribe

[Português (Brasil)](../pt-br/native_services_pubsub.md)

`@pubsub` is a real local TCP publish/subscribe library inspired by ZeroMQ PUB/SUB. A publisher binds a loopback socket and a native worker accepts clients, processes subscription/unsubscription control messages and distributes framed binary publications to matching subscribers. Publishers and subscribers can live in separate processes. The transport is a bounded Mikasa TCP framing protocol (MPS1), **not ZMTP or wire-compatible with ZeroMQ**. The native routes use the host service; the Rust target reuses this exact protocol implementation for its text API. No fake in-memory transport or external broker is used.

Use `import { ... } from @pubsub` for the reserved built-in library (canonical `native_pubsub`). For advanced binary operations, use `@buffer` with byte data and little-endian i64 descriptors. The byte bank is 1 MiB per execution; all offsets and lengths are signed `int` byte counts. Invalid bank ranges trap before access; negative results are expected failures. Positive handles refer to the owning runtime only; they are not OS socket descriptors and are never reused.

## Publish and receive text without a Buffer

Use `address()` to discover a publisher's selected ephemeral port. `next(timeout_ms)` and `receive_text(timeout_ms)` return a managed `PubSubMessage`: `status`, `topic_len` and `payload_len` are metadata; `topic()` and `payload()` return text. No caller-managed Buffer allocation or cleanup is required; close the message when finished. Copies alias the same result; `valid()` becomes false after closing, while metadata remains available. If you only need the payload, `next_text(timeout_ms)` returns a string and closes the managed result automatically (empty also means failure/timeout; use `next()` to distinguish).

```mikasa
import { Publisher, Subscriber } from @pubsub

func main() {
    publisher = Publisher::bind("127.0.0.1:0")
    subscriber = Subscriber::connect(publisher.address(),2000)
    if subscriber.subscribe("news/",2000) == 0 && publisher.publish("news/local","hello") == 1 {
        message = subscriber.next(2000)
        if message.status == 1 {
            println("${message.topic()}: ${message.payload()}")
        }
        message.close()
    }
    subscriber.close()
    publisher.close();
}
```

Status 1 means a received message (including an empty payload); -4 is a timeout and -13 is invalid UTF-8. The latter consumes the non-text message; use `receive_into` to preserve binary bytes. `local_address()` and `peer_address()` return text; an empty address indicates failure. The text API above also works on the Rust backend using the same TCP protocol core, alongside Astra VM, owned VM, JIT and hosted AOT. The Buffer-based binary and raw ABI operations below remain Astra-specific.

## Object-oriented API (recommended)

`Publisher::bind(address: &str) -> Publisher` and `Subscriber::connect(address: &str, timeout_ms: int) -> Subscriber` create **independent real TCP resources**. Each instance stores its own checked runtime handle; copying an object only aliases the same handle, and closing any alias invalidates all copies. Always check `status()` or `valid()` after construction. Close explicitly; runtime teardown is the final cleanup, not per-object RAII.

| Publisher method | Result |
| --- | --- |
| `status() -> int` / `valid() -> bool` | 0 / true if handle is usable; negative original bind error or stale handle |
| `subscribers() -> int` | Number of peers with subscriptions or negative error |
| `address() -> str` / `local_address() -> str` | Local endpoint as text; empty on error |
| `local_into(output: Buffer) -> int` | Actual bound address UTF-8 bytes, truncates output on success |
| `publish(topic: &str, text: &str) -> int` | Queued matching peers |
| `publish_buffer(topic: &str, payload: Buffer) -> int` | Binary payload |
| `publish_bytes(topic: Buffer, payload: Buffer) -> int` | Binary topic and payload |
| `close() -> int` | 0 on close; -2 on stale handle |

| Subscriber method | Result |
| --- | --- |
| `status() -> int` / `valid() -> bool` | 0 / true for a registered socket; negative original connect error or stale handle. Not a remote liveness probe. |
| `subscribe(prefix: &str, timeout_ms: int) -> int` | 0 after acknowledged subscription |
| `unsubscribe(prefix: &str, timeout_ms: int) -> int` | 0 after acknowledged removal |
| `subscribe_buffer(prefix: Buffer, timeout_ms: int) -> int` | Binary prefix |
| `unsubscribe_buffer(prefix: Buffer, timeout_ms: int) -> int` | Binary prefix removal |
| `next_text(timeout_ms: int) -> str` | Payload text only; closes result automatically, empty on failure/timeout |
| `receive_text(timeout_ms: int) -> PubSubMessage` / `next(timeout_ms: int)` | Managed message and metadata, status 1 / timeout -4 / invalid UTF-8 -13 |
| `local_address() -> str` / `peer_address() -> str` | Local/remote socket address as text |
| `receive_into(topic: Buffer, payload: Buffer, timeout_ms: int) -> PubSubReceived` | `status` 1 on success, -4 timeout, -6 too small with required lengths, other negative errors |
| `local_into(output: Buffer) -> int` / `peer_into(output: Buffer) -> int` | Local or remote socket address bytes; truncates on success |
| `close() -> int` | 0 on close; -2 on stale handle |

`PubSubReceived` contains `status`, `topic_len`, and `payload_len` (all int). The caller owns every supplied Buffer and must free it. Successful receive shrinks both buffers to the actual message; allocate sufficient fresh capacity for a larger next message. Failed receive leaves outputs unmodified. Socket errors can invalidate a subscriber even when the registered socket's address is still available.

Runnable example with multiple independent instances: [`pubsub_classes.mika`](../../examples/native/pubsub_classes.mika).

```sh
astra run examples/native/pubsub_classes.mika
astra run --owned examples/native/pubsub_classes.mika
astra jit examples/native/pubsub_classes.mika
astra native-services examples/native/pubsub_classes.mika
```

## Execution

```sh
astra run examples/native/pubsub_buffer_roundtrip.mika
astra run --owned examples/native/pubsub_buffer_roundtrip.mika
astra jit examples/native/pubsub_buffer_roundtrip.mika
astra native-services examples/native/pubsub_buffer_roundtrip.mika
mikasa vm native-services examples/native/pubsub_buffer_roundtrip.mika
```

Available in Astra VM, checked owned VM, Cranelift JIT with the `jit` feature and real checked PE/ELF x86-64 AOT through `native-services`. AOT executes machine code with a native host companion handling sockets, not an interpreter fallback. AOT services are not freestanding; `--wsl` executes ELF with network services on the Windows host. Only trusted programs should receive native host I/O. The publisher worker belongs to the service runtime; the language program itself cannot share the byte bank with native spawned workers. See [shared native services](native-services.md).

## Complete API

| Op | Public signature | Successful return |
| ---: | --- | --- |
| 780 | `func int pubsub_bind(address: int, length: int)` | Bind loopback TCP publisher; positive handle |
| 781 | `func int pubsub_connect(address: int, length: int, timeout_ms: int)` | Connect TCP subscriber; positive handle |
| 782 | `func int pubsub_subscribe(handle: int, prefix: int, length: int, timeout_ms: int)` | Subscribe byte prefix, wait for publisher ACK → 0 |
| 783 | `func int pubsub_unsubscribe(handle: int, prefix: int, length: int, timeout_ms: int)` | Unsubscribe exact byte prefix, wait for ACK → 0 |
| 784 | `func int pubsub_publish(handle: int, topic: int, length: int, descriptor: int)` | Publish binary topic/payload; number of matching peers queued |
| 785 | `func int pubsub_recv(handle: int, descriptor: int, timeout_ms: int)` | Receive one complete message; 1 on success |
| 786 | `func int pubsub_local_addr(handle: int, offset: int, capacity: int)` | Copy local socket address; byte length |
| 787 | `func int pubsub_subscribers(handle: int)` | Number of connected publisher peers with at least one subscription |
| 788 | `func int pubsub_close(handle: int)` | Close publisher/subscriber → 0 |
| 789 | `func int pubsub_peer_addr(handle: int, offset: int, capacity: int)` | Copy connected subscriber remote address; byte length |

## Topic matching and delivery

- Bind a publisher to numeric loopback `127.0.0.1:PORT` or `[::1]:PORT`; port 0 assigns an ephemeral port. `pubsub_local_addr` returns its actual endpoint. Connect a subscriber from another invocation or the same one. No DNS, wildcard/public interfaces, authentication or encrypted transport: loopback only; untrusted local users can access a bound endpoint.
- Subscribe with **binary prefixes**, not wildcards or MQTT filters. Prefix `news/` matches `news/weather` but not `other/news`. An empty prefix matches every topic, including empty topics. Matching two prefixes still yields one copy. Duplicate subscribe and absent unsubscribe are idempotent. The publisher acknowledges subscription control messages, so a successful subscribe confirms readiness for subsequent publications; no replay of earlier messages.
- `pubsub_publish` returns the number of matching subscriber queues that accepted a frame, not a delivery receipt. It may return 0. Per-peer output is ordered over TCP; no durability, history, delivery acknowledgment, automatic reconnection or retransmission at application level. A slow peer whose bounded queue fills is disconnected rather than blocking other peers. A subscriber that successfully unsubscribes can still read publications already queued before the ACK. Subsequent publications no longer match that removed prefix unless another prefix matches.

## Binary descriptors

To publish, pass a topic offset/length and a descriptor of 16 bytes, two signed i64 little-endian words (use `buffer_write_i64`). Topics/prefixes may contain arbitrary binary bytes, including embedded NUL, and can be empty (maximum 256 bytes). Payloads are 0..65,536 bytes.

| Descriptor offset | Field |
| ---: | --- |
| +0 | Payload bank offset |
| +8 | Payload byte length |

To receive, construct a 48-byte descriptor of six signed i64 little-endian words:

| Descriptor offset | Field |
| ---: | --- |
| +0 | Topic destination offset |
| +8 | Topic destination capacity |
| +16 | Payload destination offset |
| +24 | Payload destination capacity |
| +32 | Actual topic byte length (output) |
| +40 | Actual payload byte length (output) |

Destination ranges must not overlap each other or the descriptor. On success `pubsub_recv` returns 1, writes both lengths and copies the complete message (including empty payloads). On -6, lengths are written but neither destination is modified; the message remains pending until a later receive with sufficient capacity. Timeout -4 does not consume an incomplete frame; a later call can continue. Read lengths with `buffer_read_i64`. Addresses and topic/payload outputs never append NUL.

## Local publisher/subscriber example with managed classes

Bind a local `Publisher`, read its actual address into a Buffer, connect a `Subscriber`, subscribe by prefix and send binary data. `receive_into` fills separate topic and payload Buffers.

```mika
import { Publisher, Subscriber, PubSubReceived } from @pubsub
import { Buffer } from @buffer

func main() {
    publisher = Publisher::bind("127.0.0.1:0")
    if !publisher.valid() { println(publisher.status()) return }
    address = Buffer::alloc(128)
    n = publisher.local_into(address)
    if n <= 0 { println(n); address.free(); publisher.close(); return }
    subscriber = Subscriber::connect(address.to_string(),2000)
    address.free()
    if !subscriber.valid() { println(subscriber.status()); publisher.close(); return }
    println(subscriber.subscribe("news/",2000) == 0)
    binary = Buffer::from_bytes([0,255,65])
    println(publisher.publish_buffer("news/local",binary) == 1)

    topic = Buffer::alloc(64)
    payload = Buffer::alloc(64)
    received = subscriber.receive_into(topic,payload,2000)
    println(received.status == 1 && topic.to_string() == "news/local")
    println(received.payload_len == 3 && payload.get(1) == 255)
    binary.free()
    topic.free()
    payload.free()
    subscriber.close()
    publisher.close()
    return
}
```

Runnable file: [pubsub_buffer_roundtrip.mika](../../examples/native/pubsub_buffer_roundtrip.mika). Four checks print `true`.

For multiple publishers/subscribers, filtering and isolation, see [pubsub_classes.mika](../../examples/native/pubsub_classes.mika). The [raw ABI fixture](../../examples/native/service_pubsub_loopback.mika) is preserved.

## Limits, errors and cleanup

Timeouts for connect, subscribe, unsubscribe and receive are 1..60,000 ms, not infinite. Subscribe/unsubscribe share one deadline across the control write and ACK, preserving publications that arrive first. A control timeout/transport failure invalidates that subscriber because an eventual late ACK would be ambiguous; close/reconnect and resubscribe. Ordinary receive timeout is retriable without losing partial bytes. Use `pubsub_close` for both publisher and subscribers; closing publisher joins its worker and closes connections, and runtime destruction drops outstanding handles. The listener worker performs only bounded nonblocking operations. Limits per runtime: 64 total handles, max 4 publishers. Each publisher supports up to 32 TCP peers, 32 distinct prefixes per peer, up to 32 queued frames and 256 KiB per peer; subscriber ACK-time inbox shares those frame/byte limits. A resource limit fails explicitly or disconnects a slow peer; it does not silently simulate messaging.

| Code | Meaning |
| ---: | --- |
| -1 | Other OS/runtime failure |
| -2 | Invalid handle or wrong type |
| -3 | Invalid input, endpoint, timeout or overlapping receive ranges |
| -4 | Timeout |
| -6 | Insufficient destination capacity |
| -7 | Connection refused |
| -8 | Address unavailable/in use |
| -9 | Disconnected or invalidated subscriber |
| -10 | Permission denied |
| -11 | Endpoint/subscription/queue resource limit |
| -12 | Invalid wire frame/protocol |

Physical bank range errors trap separately. Receive destination capacities do not include NUL. Connect validates numeric loopback endpoints only. This protocol is for trusted local applications; no ZMTP interoperability, IPC Unix sockets, network authentication/TLS, peer discovery, REQ/REP, router/dealer, persistence or QoS.

## Wire framing (MPS1)

Header is 11 bytes: four bytes ASCII `MPS1`, kind u8, topic length u16 big-endian, payload length u32 big-endian; then topic bytes followed by payload bytes. Kinds: 1 subscribe (topic is binary prefix, empty payload), 2 unsubscribe (same), 3 publication (topic & payload), 4 ACK (no topic and single status byte: 0 accepted, 1 subscription limit). The publisher validates framing and closes malformed connections; only control kinds are accepted from subscribers. The subscriber validates publication/ACK framing before allocating. Little-endian descriptors are separate from the network's big-endian header.

See [native runtime tests](../../crates/astra-vm/src/native_services/pubsub.rs) and [backend CLI test](../../crates/astra-vm/tests/native_pubsub_cli.rs). Related libraries: [TCP/UDP](native_services_net.md), [MQTT](native_services_mqtt.md), [QUIC](native_services_quic.md), [TLS](native_services_tls.md).

## Managed procedural helpers (compatibility)

These helpers accept strings or managed Buffer objects. Output is truncated to its actual length only after successful receive; preserve error status codes and check capacity before reuse.

`PubSubReceived { status: int, topic_len: int, payload_len: int }`

- `int pubsub_bind_on(address: &str)`
- `int pubsub_connect_to(address: &str, timeout_ms: int)`
- `int pubsub_subscribe_to(handle: int, prefix: &str, timeout_ms: int)`
- `int pubsub_unsubscribe_from(handle: int, prefix: &str, timeout_ms: int)`
- `int pubsub_subscribe_buffer(handle: int, prefix: Buffer, timeout_ms: int)`
- `int pubsub_publish_buffer(handle: int, topic: &str, payload: Buffer)`
- `int pubsub_publish_bytes(handle: int, topic: Buffer, payload: Buffer)`
- `int pubsub_local_into(handle: int, data: Buffer)`
- `int pubsub_peer_into(handle: int, data: Buffer)`
- `PubSubReceived pubsub_receive_into(handle: int, topic: Buffer, payload: Buffer, timeout_ms: int)`

Managed example:

```mika
import { Buffer } from @buffer
import { pubsub_bind_on, pubsub_local_into, pubsub_connect_to, pubsub_subscribe_to, pubsub_publish_buffer, pubsub_receive_into, pubsub_close } from @pubsub
func main() {
    publisher = pubsub_bind_on("127.0.0.1:0")
    address = Buffer::alloc(64)
    n = pubsub_local_into(publisher,address)
    address.truncate(n)
    subscriber = pubsub_connect_to(address.to_string(),3000)
    println(subscriber > 0)
    println(pubsub_subscribe_to(subscriber,"news/",3000) == 0)
    message = Buffer::from("hello")
    println(pubsub_publish_buffer(publisher,"news/local",message) == 1)
    topic = Buffer::alloc(64)
    payload = Buffer::alloc(64)
    received = pubsub_receive_into(subscriber,topic,payload,3000)
    println(received.status == 1)
    println(topic.to_string())
    println(payload.to_string())
    message.free()
    address.free()
    topic.free()
    payload.free()
    status = pubsub_close(subscriber)
    println(status == 0 && pubsub_close(publisher) == 0)
}
```

### Managed binary messages

`Publisher.publish_binary(topic,Vec<int>)` accepts byte values 0–255 and
at most 65536 bytes. `Subscriber.receive_binary(timeout_ms)` returns
`PubSubBinary`, preserving NUL and non-UTF-8. Access independent copies
with `topic_bytes()` and `payload_bytes()`; `topic_len`, `payload_len`,
`status`, `valid()` and `close()` provide status and lifecycle.
An empty payload succeeds with status 1. Closing invalidates aliases.
