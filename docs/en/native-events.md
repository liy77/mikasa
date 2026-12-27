# Events (@events)

[Português (Brasil)](../pt-br/native-events.md)

Independent event emitters and typed subscription queues, available through Astra VM, checked ownership, JIT, and service-backed PE/ELF AOT. The listener queue is process-local, not a distributed message broker. For network topics use [MQTT](native_services_mqtt.md) or [PubSub](native_services_pubsub.md).

## Subscribe, emit and receive

```mikasa
import { EventEmitter } from @events

func main() {
    bus = EventEmitter::new()
    first = bus.on("message")
    second = bus.on("message")
    bus.emit_text("message","hello")
    println(first.next_text())
    println(second.next_text())
    first.close()
    second.close()
    bus.close();
}
```

Each emitter owns separate subscriptions. Every matching subscription receives its own FIFO copy of the bytes, even if the original Buffer is edited or freed. `once` queues at most one matching event and disarms; consume the queued event and explicitly close the subscription. Exact names or `"*"` (wildcard) match; "*" cannot be emitted. This is a cooperative queue API, not an asynchronous callback scheduler. Native general-purpose stored closures/function pointers are not yet supported; call your handler after a successful receive.


`next_text()` returns the string and closes the result automatically (an empty string may also mean an empty queue or failure). For a checked result, `receive_text()` or `next()` return a managed `EventText` with `status`, `source`, `code` and `name_length`; `name()` and `text()` return the strings. Close the event when finished with `event.close()`; copies alias the same result; `valid()` becomes false after closing and metadata remains available. Zero is a valid empty event, -4 is an empty queue, and -13 means consumed non-UTF-8 data (use `receive_into` for binary data). No caller-managed Buffer needs freeing. The text API also works on the Rust backend using the same bounded queue core. Buffer-based operations and WebSocket observations remain Astra-specific.

## EventEmitter

| Method | Meaning |
|---|---|
| `EventEmitter::new()` / `create()` | New independent emitter |
| `on(name: &str)` | New EventSubscription |
| `once(name: &str)` | New one-shot EventSubscription |
| `emit(name: &str, payload: Buffer)` | Copy binary data to matching subscriptions; count delivered |
| `emit_text(name: &str, payload: &str)` | Emit UTF-8 text |
| `emit_empty(name: &str)` | Emit without data |
| `off(subscription: EventSubscription)` | Remove subscription belonging to this emitter |
| `valid()` / `status()` | Liveness and result status |
| `close()` | Close emitter and all its subscriptions |

## EventSubscription and Event

| Method | Meaning |
|---|---|
| `next_text()` | Next text string, closes result automatically (empty on failure/empty queue) |
| `receive_text()` / `next()` | Managed text event with metadata; status -4 empty, -13 invalid UTF-8 |
| `receive(data: Buffer, name: Buffer)` | Fetch event with payload and name, trim both only on success |
| `receive_into(data: Buffer)` | Fetch payload; use for exact-name subscriptions |
| `pending()` | Pending event count |
| `pending_length()` | Next payload length, -4 if empty |
| `dropped()` | Cumulative notifications lost due to capacity in protocol observations |
| `valid()` / `status()` / `close()` | Resource lifecycle |

`Event.status` is the payload byte count, including zero for a successful empty event. -4 means no event yet, -6 means output too small (the event remains queued), -2 is stale handle, -3 invalid value, -11 queue/resource limit. `Event.source` is the protocol source handle or 0 for locally emitted events; `code` is protocol-specific, `name_length` is the event name byte count. After a successful receive the buffers have the exact received length: allocate a new Buffer with enough capacity for the next event. Assignment aliases the resource. Close it explicitly; closing one emitter cannot affect another.

Capacity: 128 emitters, 512 subscriptions, UTF-8 names up to 128 bytes (nonempty, no control characters), payload up to 512 KiB subject to buffer capacity, 64 pending per subscriber, 4096 in total and 8 MiB combined logical queue bytes. Custom emission is atomic: if any matching queue cannot accept it, no subscription receives it; return -11. For a protocol operation that has already happened, the original result is preserved and dropped notifications are counted explicitly.

## Real WebSocket events

See [WebSocket](native_services_ws.md) for `server.on("connection")`, `socket.on("message")`, `socket.on("close")`, and polling. Event listeners are individual to each server/connection.

## Low-level ABI

| Function | Arguments and result |
|---|---|
| `event_create()` | positive handle or status |
| `event_subscribe(emitter,name_offset,name_length,once)` | subscription handle; once 0/1 |
| `event_emit(emitter,name_offset,name_length,descriptor)` | delivered count; 16-byte descriptor [payload offset, payload length] |
| `event_receive(subscription,payload_offset,capacity,descriptor)` | 40-byte descriptor [name offset, name capacity, actual name length (out), source (out), code (out)]; payload length or error |
| `event_pending(subscription)` | queue length |
| `event_off(emitter,subscription)` | 0 or -2 |
| `event_unsubscribe(subscription)` | 0 or -2 |
| `event_close(emitter)` | 0 or -2 |
| `event_status(handle,kind)` | kind 1 emitter, 2 subscription; 0 if valid |
| `event_pending_length(subscription)` | payload bytes or -4 |
| `event_dropped(subscription)` | dropped notification count |

Descriptors contain little-endian i64 values; name, payload and descriptors must not overlap. Prefer the managed classes above.

### Binary events

`emit_bytes(name,Vec<int>)` accepts byte values 0–255, including NUL and
non-UTF-8, up to 524288 bytes per message. `receive_bytes()` returns an
`EventBinary`: `valid()`, `name()`, `bytes()` (independent copy),
`status`, `code`, `source`, `name_length`, and `close()`.
An empty event succeeds with status 0; an empty queue has negative
status. Closing the result invalidates aliases.
