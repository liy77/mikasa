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
| `button(text,width,height)` | Actual Mocida button; use buttonEvent to poll click events. |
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

The expanded programmatic surface below covers common Mocida widgets. Arbitrary animation/scene APIs, live reconfiguration after show(), callback closures into Mikasa, and text readback are not exposed. For these features use the existing MocidaUI renderer/host API. The counter, switch and slider interact within the native widget tree; they do not simulate callback results in Mikasa.

## Expanded native controls and reusable components

Use `widget(kind, label, propertiesJson)` and `beginContainer(kind, propertiesJson)` / `endContainer()` for the typed, validated Mocida surface. The `label` is the positional text for text/button/radio/checkbox/switch/textarea/tab items, or the path for Image. Pass an empty label for controls that use named properties. The JSON object is **data**, not source code; unknown widgets/properties, duplicate IDs, invalid ranges, and arbitrary `onClick` code are rejected. Colors accept integer RGB or `"#rrggbb"` / `"#rrggbbaa"`. Strings are escaped before generating the private view. Coordinates and dimensions use pixels. Each component can be a normal Mikasa function/class that receives a Window; no `.mui` file is authored.

```mikasa
import { Window } from @uikit
func main() {
    app = Window::new("Preferences", 480, 380)
    app.beginGrid(2, 10, 40)
    app.checkbox("Notifications", true)
    app.widget("RadioButton", "Local", "{\"group\":\"scope\",\"selected\":true}")
    app.endContainer()
    app.progress(64, 100, 400, 12)
    app.buttonEvent("Save", 400, 44, 42)
    if app.show() == 0 {
        event = app.pollEvent(30000)
        if event == 42 { println("Saved") }
    }
    app.close()
}
```

| Control/container | Selected supported properties |
| --- | --- |
| `Text`, `Button` | `size`, `fontSize`, `fontFamily`, `weight`, `textAlign`, `color` (Text), `background`, `hoverBackground`, `textColor`, `radius`, `enabled` (Button) |
| `Input`, `TextArea` | `value`, `placeholder`, `size`, `fontFamily`, `background`, `textColor`, `placeholderColor`, `caretColor`, `selectionColor`, `borderColor`, `borderColorFocused`, `radius`, `padding`, `maxLength`, `password`, `autofocus` |
| `Checkbox`, `RadioButton`, `Switch` | `value` or `selected`, `group` (radio), `size`, `labelSize`, `textColor`, control-specific fill/mark/dot/knob colors |
| `Slider`, `ProgressBar`, `Spinner` | `value`, `min`, `max`, `trackColor`, `fillColor`, `knobColor`, `trackHeight`, `knobRadius`, `indeterminate`, `radius`, `color`, `thickness`, `speed` as applicable |
| `Image`, `Icon` | Local Image path, `fillMode`, `radius`; Icon `glyph`, `fontFamily`, `size`, `tint`, local `fallback` |
| `Stack`, `HStack`, `VStack` | `orientation`, `gap`, `padding`, `align`, `justify`, `wrap`, `rowGap`, `columnGap`, per-edge padding |
| `Grid`, `GridView`, `ListView` | `columns`, `cellWidth`, `cellHeight`, `gap`, `itemHeight` as applicable |
| `Scroll` | `direction`, `gap`, `wheelSpeed`, `dragScroll`, `scrollbar`, scrollbar colors/width |
| `Rectangle`, `Glass`, `Popup` | `background`, `radius`, `borderColor`, `borderWidth`, `padding`, `gap`, `zIndex`, `visible` |
| `Dialog` | `cardWidth`, `cardHeight`, `cardColor`, `backdropColor`, `radius`, `dismissOnBackdrop`, `visible` |
| `TabBar`, `SegmentedControl`, `NavBar` | `selected`, theme colors and sizing; only `TabItem`, `Segment`, `NavItem` respectively as children (`symbol`, local `icon`, `value` as applicable) |

The common `id`, `width`, `height`, `x`, `y`, `opacity` properties are also accepted. See the native Mocida host version for platform-specific styling differences. Colors and properties are checked by a closed allowlist, not copied as raw MUI. This is a native programmatic control surface, rather than support for every arbitrary MUI expression or specialized 3D/media component.

Convenience methods: `checkbox(label, checked)`, `progress(value, max, width, height)`, `spinner(radius, color)`, `beginGrid(columns, gap, cellHeight)`, `beginScroll(width, height, gap)`, `beginList(width, height, itemHeight)`, `beginTabs(width, height, selected, eventId)`, `tab(label)`, `buttonEvent(label, width, height, eventId)`, `sliderEvent(min, max, value, eventId)`. Close nested containers using `endContainer()`.

### Actual host events

A positive, unique `eventId` enables a button click or integer slider/tab/segmented selection change. `pollEvent(timeoutMs)` returns its ID (0 if no event); `eventValue()` returns the last event value (1 for a click, current integer for slider, selected zero-based index for tabs/segments). Value changes are coalesced using a real MUI signal timer at 50 ms. Each window owns a separate bounded 256-event queue; `droppedEvents()` reports overflow. No callback closures cross the renderer process. The host is the authority: input widgets work locally, but arbitrary text readback, live external changes, and arbitrary callback closures are not implemented. Render failures still surface through `status()`/`wait()` and `capture()`.

[Dashboard screenshot fixture](../../examples/native/uikit_dashboard.mika) · [Interactive event fixture](../../examples/native/uikit_events.mika).

[Open the real expanded dashboard screenshot](https://liy77.github.io/mikasa/assets/uikit-dashboard.png) (640 × 620, Windows Direct3D12).

Expanded control validation (2026-12-25, Windows x86-64): 22 builder checks on VM, owned VM and AOT PE; 24 dashboard checks with byte-identical PNG across VM, owned VM, PE, WSL ELF with Windows broker and generated Rust. `scripts/test-uikit-events.ps1` drives Mocida’s own hidden native automation without moving the system pointer: button 42/1, slider 43/82, tab 44/1 on VM, owned VM and PE. JIT was not executed in this round.
