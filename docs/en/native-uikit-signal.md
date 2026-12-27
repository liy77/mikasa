# Native UIKit SignalBridge (typed live signals)

[Português (Brasil)](../pt-br/native-uikit-signal.md)

Use ordinary `@uikit` SignalBridge directly in **Native AOT**. The same API is also available on VM, optional JIT and generated Rust. Typed IPC accesses live state in the Mocida renderer, without cross-process pointers or simulated values.

The official `mui-signal-host` is in [Mocida revision 2ef7eaa](https://github.com/liy77/mocida/tree/2ef7eaa46a1d6ccc4994e46832dd0e333f7c142c/mocida-rs/mui-dev). For the full 4096-byte payload boundary and extra validation, apply the [companion protocol patch](../../scripts/mocida-signal-host-2ef7eaa-bounds.patch) to that revision after `git apply --check`. The protocol parser tests and host type check passed; a linked desktop GUI still requires real-device validation.

Build the dedicated `mui-signal-host` binary with `--features standalone-native` following the corresponding Mocida native library instructions. Set `MUI_SIGNAL_HOST_BIN` to the trusted executable or place it on PATH. Run your program with `mikasa run main.mika` (Native AOT by default). Windows (Win32), Linux (GTK) and macOS (AppKit) need a matching renderer. Startup checks the protocol and required capabilities; an absent or incompatible renderer fails explicitly, without SDL fallback.

```mikasa
import { Window, SignalBridge, SignalRead } from @uikit

func main() {
    w = Window::new("Volume",400,300)
    w.signal_slider(1,0,100,25)
    w.signal_int(2,-2147483648)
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
| Window.signal_int(id, initial) | Declare a real native integer signal and live label |
| Window.signal_slider(id, min, max, initial) | Declare a native slider and live label backed by the same signal |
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

## Boolean, text and named signals

`SignalBridge::bind(w,id)` uses a numeric ID. For an existing MUI file, `Window::open_mui("panel.mui")` and `SignalBridge::bind_named(w,"caption")` select a named signal. `NamedSignalBridge::bind(w,"caption")` is equivalent. Both offer the same reads and writes; the signal must exist and have the matching type.

| API | Behavior |
|---|---|
| `signal_bool(id, initial)` | Declare a 0/1 boolean. |
| `signal_string(id, initial)` | Declare UTF-8 text. |
| `get_bool()` / `set_bool(value)` | Read a boolean and acknowledge writes. Use `get_i32().ok()` to distinguish false from failure. |
| `get_string()` → SignalText | Managed result: `ok()`, `status()` and `text()`. Release using `close()`. |
| `set_string(value)` | Send up to 4096 UTF-8 bytes, without NUL. |
| `get_string_into(out)` | Buffer-based alternative on Astra profiles; returns length or a negative error. |

For text, no Buffer import is necessary: `SignalText.text()` returns a string; check `ok()` (empty text is also valid), then release the result with `close()`. `NamedSignalBridge.close()` releases only the bound name, not the window. Names are 1–64 bytes, ASCII identifiers starting with a letter or `_`, followed by letters, digits or `_`.

After opening a window with a `caption` signal:

```mikasa
caption = SignalBridge::bind_named(w,"caption")
println(caption.set_string("Olá!"))
reading = caption.get_string()
if reading.ok() { println(reading.text()) }
reading.close()
caption.close()
```

[Numbered signal fixture](../../tests/fixtures/uikit_signal_portable.mika) · [Named signal fixture](../../tests/fixtures/uikit_named_signal_portable.mika). IPC integration evidence is not a claim about rendered pixels, physical input or every renderer.
