# Programmatic Mocida UI (@uikit)

[Português (Brasil)](../pt-br/native-uikit.md)

Build a window directly in a normal Mikasa file. Import the Window class from @uikit; you do not write a .mui file or a declarative view. The same bounded builder is shared by the Astra service gateway and the generated Rust library. The installed Mocida mui-dev process renders the actual controls using Mocida's native renderer. Internally a private temporary .mika view is generated and passed to that renderer; no shell, simulated widgets, or browser renderer is involved.

## First window

```mikasa
import { Window } from @uikit
func main() {
    app = Window::new("Mikasa UIKit",580,440)
    println(app.valid())
    app.text("Welcome",30,16777215)
    app.button("Continue",160,42)
    app.counter("Count",3)
    app.toggle("Enabled",true)
    app.slider(0,100,65)
    app.input("Your name",220,42)
    if app.show() == 0 {
        app.wait(60000)
    }
    app.close()
}
```

Install Mocida's native renderer first, then set MUI_DEV_BIN to its built mui-dev executable (including its DLLs/shared libraries). The library also finds a sibling mui-dev executable, a prebuilt workspace selected by MOCIDA_RS_DIR, or mui-dev installed on PATH. It does not build or download dependencies at runtime.

```sh
mikasa run --services main.mika
mikasa run --backend vm main.mika
mikasa run --backend rust main.mika
```

The optional JIT uses mikasa run --backend jit main.mika. In earlier Astra entry points, astra native-services main.mika, astra run main.mika, and astra jit main.mika select the equivalent execution modes. Native AOT runs real PE/ELF machine code and brokers UIKit services; it is not freestanding. Windows and Linux x86-64 are the hosted AOT targets; the installed Mocida renderer is platform-dependent. No cross-platform GPU/renderer parity is implied.

## Public Window methods

| Method | Description |
| --- | --- |
| `Window::new(title,width,height)` | Allocate an independent window builder; dimensions in pixels, between 1 and 8192. |
| `valid(), status()` | Validity and lifecycle; status 0 building, 1 host running, 2 host exited successfully, negative error. |
| `background(rgb)` | Set window background; integer RGB from 0 through 16777215. |
| `text(text,size,rgb)` | Text with font size 1–128 and RGB color. |
| `button(text,width,height)` | Actual Mocida button; no Mikasa callback bridge yet. |
| `input(placeholder,width,height)` | Single-line editable input. |
| `textArea(text,width,height)` | Multiline text area. |
| `rectangle(width,height,rgb)` | Colored rounded rectangle. |
| `image(path,width,height)` | Local image, resolved to an absolute existing file before launching. |
| `counter(label,initial)` | Local reactive counter with plus and minus buttons. |
| `toggle(label,checked)` | Actual Mocida switch, with local interaction. |
| `slider(min,max,value)` | Actual native slider with initial value. |
| `spacer(length)` | Transparent spacer (0–256 px). |
| `divider(rgb)` | Fixed 240-pixel divider. |
| `beginStack(horizontal,gap,padding)` | Begin nested native horizontal or vertical stack; spacing and padding 0–256. |
| `endStack()` | End nested stack. |
| `show()` | Start the native renderer process. Successful spawn is not itself proof of a rendered frame. |
| `wait(ms)` | Wait for host exit, up to 120000 ms. Returns native renderer exit code, or -12 on timeout. |
| `capture(path,ms)` | Render in a separate hidden Mocida window and save a complete PNG; refuses existing output. Must precede show(). |
| `close()` | Release the handle, reap its host process if running and remove owned temporary source files. |

Builder operations return 0 on success and negative status on failures: -1 host I/O/renderer failure, -2 invalid handle, -3 invalid input, -7 wrong state (including unclosed stacks or an already running host), -11 capacity, -12 timeout. The builder accepts at most 16 simultaneous windows, 256 widget/stack entries per window, nesting 16 and 4096 bytes per text field. Call close explicitly on each window. The Rust handle registry is local to the creating thread; handles are not cross-thread resources. Only trusted applications should launch a renderer that has host filesystem access.

## Reproducible screenshot

The repository example [uikit_window.mika](../../examples/native/uikit_window.mika) captures a 580 × 440 PNG with actual text, button, rectangle, counter, switch, slider and input. Use a fresh working directory without uikit-preview.png, and the configured native renderer. [Open the Windows Direct3D12 capture](https://liy77.github.io/mikasa/assets/uikit-preview.png).

```sh
mikasa run --services examples/native/uikit_window.mika
```

Validation on 24 December 2026, Windows x86-64 Direct3D12: VM, hosted AOT PE and generated Rust each ran the same example with 15 successful checks and produced byte-identical PNGs (14,207 bytes; SHA-256 `8033417c721eda04752436c8d84ec048acf28c7eee51c71c57801bffc4ea4c70`). This is rendering correctness evidence, not a performance result or a test of other renderers.

The screenshot route includes renderer startup, GPU initialization, eight frames, PNG encoding and host cleanup; this is not a pure widget throughput benchmark. No speedup over Rust or Blood is asserted without matched measurements.

This initial programmatic surface does not expose all Mocida widgets, arbitrary animation/scene APIs, live reconfiguration after show(), callback closures into Mikasa, or data readback from the renderer. For these features use the existing MocidaUI renderer/host API. The counter, switch and slider interact within the native widget tree; they do not simulate callback results in Mikasa.

