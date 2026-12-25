# Native UIKit SignalBridge (typed live signals)

[Português (Brasil)](../pt-br/native-uikit-signal.md)

Hosted Native AOT, VM and generated Rust access the live integer signals
of a compatible Mocida native desktop renderer. The bridge is a typed IPC
connection, not a raw pointer to another process and not a cached event value.
Precise retains its separate linked Rust SignalBridge API.

The compatible host source is available as a [reproducible patch](../../scripts/mocida-signal-host-b83b1a7.patch) for Mocida commit `b83b1a7ae4b973cfda47fc1c95d65b347896753b`. It is not yet in the upstream Mocida main or a released renderer. In a matching clean Mocida checkout, verify and apply it using `git apply --check` and `git apply`. Follow the native library build instructions of that checkout and build the `mui-signal-host` binary with `--features standalone-native`. The patch passes source application and Rust type checking; real linked desktop execution remains unverified.

Build the matching Mocida checkout's dedicated **mui-signal-host** binary
with its native desktop library (standalone-native feature). Set
MUI_SIGNAL_HOST_BIN to that trusted renderer executable, or place it next
to the SDK/PATH. Windows, Linux GTK and macOS AppKit require their matching
native library. A normal mui-dev or older mui-native is not a substitute.
The signal window negotiates protocol version 1 and the expected native
backend after mounting. An incompatible or missing renderer fails show();
there is no SDL fallback. Ordinary Window usage without bridge signals
continues to launch the existing renderer.

```mikasa
import { Window, SignalBridge, SignalRead } from @uikit

func main() {
    w = Window::new("Volume",400,300)
    w.signalSlider(1,0,100,25)
    w.signalInt(2,-2147483648)
    volume = SignalBridge::bind(w,1)
    if w.show() != 0 {
        w.close()
        return
    }
    reading = volume.get_i32()
    if reading.ok() {
        println(reading.value())
    }
    println(volume.set_i32(40))
    next = volume.get_i32()
    if next.ok() {
        println(next.value())
    }
    w.close()
}
```

| API | Behavior |
|---|---|
| Window.signalInt(id, initial) | Declare a real native integer signal and live label |
| Window.signalSlider(id, min, max, initial) | Declare a native slider and live label backed by the same signal |
| SignalBridge::bind(window, id) | Bind an identifier to the owning window |
| get_i32() → SignalRead | Read actual renderer state; check ok()/status() before value() |
| set_i32(value) | Status 0 only when the live native signal update is acknowledged |

Unique IDs are 1–256; signed integer bounds are i32, slider bounds are
−32,767..32,767 with min < max. Values outside a slider's range are rejected
before mutation. Before show(), after close(), or with an unknown signal,
the bridge fails. Requests are serial, bounded, and a timeout or mismatched
reply kills the incompatible connection. SignalRead.value() is meaningful
only when status() is 0; a failed read never pretends to contain a live value.
Capture is not supported for signal windows. Native preflight may reject
otherwise unsupported controls/layouts without opening a different backend.

The protocol fixture validates actual process IPC but is not a GUI test;
the matching native renderer build and real window interaction must be
tested separately.

## Boolean and string signals

The window API also exposes booleans as 0/1 integers and UTF-8 string signals. The protocol client and IPC fixture support these requests; the desktop renderer must implement the string messages. Actual GUI execution with the extension still needs validation.

| API | Behavior |
|---|---|
| Window.signalBool(id, initial) | Declare a boolean as 0/1. |
| Window.signalString(id, initial) | Declare a UTF-8 signal, up to 4096 bytes. |
| get_bool() / set_bool(value) | Convenience read: false also means failure. Use get_i32().ok() to distinguish. The write returns a status. |
| get_string_into(out: Buffer) | Returns bytes of UTF-8 written or a negative status; no NUL terminator is assumed. |
| set_string(value: &str) | Sends up to 4096 bytes and returns acknowledgement status. |
