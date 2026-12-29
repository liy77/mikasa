# @uikit — complete reference

[Português (Brasil)](../pt-br/native-uikit.md)

Build desktop interfaces in **Native AOT** with typed components, events and live Mocida signals. App logic compiles to native machine code; the specialized renderer runs separately. Direct Rust integration is not required. The library does not automatically install the renderer.

[First window](#first-window) · [Lifecycle](#window-lifecycle) · [Controls](#controls-and-feedback) · [Layout](#layout-and-composition) · [Anchors](#anchors-and-positioning) · [Events](#events-and-polling) · [Properties](#json-properties) · [Errors](#limits-and-errors) · [Desktop glass](#live-desktop-glass-overlay-windows) · [Advanced host](#advanced-in-process-mocida-integration) · [Captures](#reproducible-screenshot)

| Profile | Import | Execution |
| --- | --- | --- |
| Native AOT (primary) | `Window`, `SignalBridge`, `DesktopGlass` | Hosted native machine code; compatible external renderer. Same API on VM, optional JIT and generated Rust. |
| Advanced linked host | Borrowed `mui-runtime` APIs | Optional Rust integration; not required by ordinary SignalBridge. |

## First window

```mikasa
import { Window, Text, Button, Counter, Toggle, Slider, Input, Color } from @uikit
func main() {
    app = Window::new("Mikasa UIKit",580,440)
    println(app.valid())
    app.widget(Text::new("Welcome",30,Color::white()))
    app.widget(Button::new("Continue",160,42))
    app.widget(Counter::new("Count",3))
    app.widget(Toggle::new("Enabled",true))
    app.widget(Slider::new(0,100,65))
    app.widget(Input::new("Your name",220,42))
    if app.show() == 0 {
        app.wait(60000)
    }
    app.close()
}
```

Install Mocida's compatible renderer first, then set MUI_DEV_BIN to its built mui-dev executable (including its DLLs/shared libraries). The library also finds a sibling mui-dev executable, a prebuilt workspace selected by MOCIDA_RS_DIR, or mui-dev installed on PATH. It does not build or download dependencies at runtime.

```sh
mikasa run --services main.mika
```

Native AOT with services is the primary route. Complementary routes can be selected with `--backend vm`, `--backend jit` (optional feature) or `--backend rust`. Native AOT runs real PE/ELF machine code and brokers UIKit services; it is not freestanding. Windows and Linux x86-64 are the hosted AOT targets; the installed Mocida renderer is platform-dependent. No cross-platform GPU/renderer parity is implied.

## Window lifecycle

| Signature | Description |
| --- | --- |
| `Window::new(title: &str, width: int, height: int) -> Window` | Create an independent builder; dimensions 1–8192 px, nonempty title. |
| `Window::open_mui(path: &str) -> Window` | Prepare an existing local MUI file (path up to 4096 bytes); `show()` starts the compatible signal renderer. |
| `valid() -> bool` | True if status is nonnegative. It does not mean a window has rendered. |
| `status() -> int` | 0 building, 1 running, 2 successful exit, negative error. |
| `background(color: int) -> int` | Set window RGB background before launch. |
| `show() -> int` | Start renderer process; requires a nonempty balanced builder tree or an existing MUI file. |
| `wait(timeout: int) -> int` | Wait for exit (0–120000 ms); returns renderer exit code or negative error. |
| `capture(path: &str, timeout: int) -> int` | Before show, save a complete PNG in a new file; timeout 100–120000 ms. |
| `close() -> int` | Release handle, stop/reap renderer and remove its temporary files. |

## Controls and feedback

| Signature | Description |
| --- | --- |
| `text(text: &str, size: int, color: int) -> int` | Text; font size 1–128 and RGB. |
| `button(text: &str, width: int, height: int) -> int` | Button without an event delivered to Mikasa. |
| `input(text: &str, width: int, height: int) -> int` | Single-line input with placeholder. |
| `text_area(text: &str, width: int, height: int) -> int` | Editable multiline text area. |
| `rectangle(width: int, height: int, color: int) -> int` | Colored rounded rectangle. |
| `image(path: &str, width: int, height: int) -> int` | Resolve an existing local image. |
| `counter(text: &str, initial: int) -> int` | Local reactive counter: initial -1000000–1000000. |
| `toggle(text: &str, checked: bool) -> int` | Local switch. |
| `slider(min: int, max: int, value: int) -> int` | Local slider, min < max and min <= value <= max. |
| `signal_int(signal: int, initial: int) -> int` | Declare an integer signal and live label; dedicated native renderer. |
| `signal_bool(signal: int, initial: bool) -> int` | Declares a 0/1 signal and live label; compatible renderer. |
| `signal_string(signal: int, initial: &str) -> int` | Declares a UTF-8 signal, limited to 4096 bytes; requires the renderer string protocol. |
| `signal_slider(signal: int, min: int, max: int, value: int) -> int` | Declare a slider and label bound to one live native integer signal. |
| `checkbox(label: &str, checked: bool) -> int` | Checkbox with initial boolean value. |
| `progress(value: int, max: int, width: int, height: int) -> int` | Progress indicator; max > 0, value in 0..max. |
| `spinner(radius: int, color: int) -> int` | Indeterminate spinner, radius 0–256 and RGB. |
| `spacer(length: int) -> int` | Transparent spacer, 0–256 px. |
| `divider(color: int) -> int` | Fixed 240-pixel divider, RGB. |

## Typed components

Import individual controls and pass their constructors directly to `widget(component: Widget)`. No label for a control type or JSON string is required.

```mikasa
import { Window, Text, Rectangle, ButtonEvent, Color } from @uikit
func main() {
    app = Window::new("Typed widgets", 480, 360)
    app.widget(Text::new("Hello!", 24, Color::white()))
    app.widget(Rectangle::new(180, 80, Color::blue()))
    app.widget(ButtonEvent::new("Save", 140, 40, 7))
    app.show()
    app.wait(30000)
    app.close()
}
```

`Widget` is a one-shot managed descriptor: `widget()` consumes it, even when the renderer rejects the arguments. Call `close()` if a descriptor is discarded instead. The previous three-argument API is now named `widget_json(kind, label, properties_json)`; update existing call sites. Advanced layout/style props, custom containers and native-only controls still use the explicitly named escape hatch. Existing direct methods such as `app.text()` remain unchanged.

| Constructor | Equivalent |
| --- | --- |
| `Text::new(label: &str, size: int, color: int)` | `app.text(...)` |
| `Button::new(label: &str, width: int, height: int)` | `app.button(...)` |
| `Input::new(label: &str, width: int, height: int)` | `app.input(...)` |
| `Rectangle::new(width: int, height: int, color: int)` | `app.rectangle(...)` |
| `TextArea::new(label: &str, width: int, height: int)` | `app.text_area(...)` |
| `Image::new(path: &str, width: int, height: int)` | `app.image(...)` |
| `Counter::new(label: &str, initial: int)` | `app.counter(...)` |
| `Toggle::new(label: &str, checked: bool)` | `app.toggle(...)` |
| `Slider::new(minimum: int, maximum: int, value: int)` | `app.slider(...)` |
| `Spacer::new(length: int)` | `app.spacer(...)` |
| `Divider::new(color: int)` | `app.divider(...)` |
| `RadioButton::new(label: &str, group: int, selected: bool)` | Native grouped selection, group 1–256. |
| `Checkbox::new(label: &str, checked: bool)` | `app.checkbox(...)` |
| `ProgressBar::new(value: int, maximum: int, width: int, height: int)` | `app.progress(...)` |
| `Spinner::new(radius: int, color: int)` | `app.spinner(...)` |
| `ButtonEvent::new(label: &str, width: int, height: int, event_id: int)` | `app.button_event(...)` |
| `SliderEvent::new(minimum: int, maximum: int, value: int, event_id: int)` | `app.slider_event(...)` |
| `FlexSpacer::new(length: int)` | `app.flex_spacer(...)` |
| `StretchDivider::new(color: int)` | `app.stretch_divider(...)` |

## Menus, navigation and grids

Use `Menu::new(gap, padding)` to group actions in a column inside the window. Each `MenuItem::new(label, width, height, event_id)` sends its own button event. Read the ID with `poll_event()` and implement the action in your program. This leaves the system menu bar unchanged.

Use a zero-based initial index. Pair `SegmentedControl::new(width, height, selected, event_id)` with `Segment::new(label)` and `NavBar::new(width, height, selected)` with `NavItem::new(label)`. The navigation bar does not change pages automatically. For a scrolling grid use `GridView::new(columns, cell_width, cell_height, height)`. Allow 50 px for insets and scrolling, plus 10 px between columns.

```mikasa
import { Window, Menu, MenuItem, SegmentedControl, Segment,
         NavBar, NavItem, GridView, ButtonEvent, VStack, Align } from @uikit

func main() {
    app = Window::new("Mikasa", 420, 520)
    app.layout(VStack::fill(12, 24, Align::stretch()))
    app.begin(NavBar::new(372, 56, 0))
    app.widget(NavItem::new("Home"))
    app.widget(NavItem::new("Files"))
    app.end()
    app.begin(Menu::new(8, 0))
    app.widget(MenuItem::new("New", 372, 42, 10))
    app.widget(MenuItem::new("Open", 372, 42, 11))
    app.end()
    app.begin(SegmentedControl::new(372, 40, 0, 21))
    app.widget(Segment::new("Day"))
    app.widget(Segment::new("Week"))
    app.end()
    app.begin(GridView::new(2, 156, 52, 128))
    app.widget(ButtonEvent::new("A", 156, 40, 31))
    app.widget(ButtonEvent::new("B", 156, 40, 32))
    app.end()
    app.show()
    app.wait(60000)
    app.close()
}
```

## Typed layouts and colors

No property JSON is needed for simple stacks and layers. `HStack::new(spacing, padding, alignment)`, `VStack::new(spacing, padding, alignment)`, and `ZStack::new(height, alignment, padding)` return a reusable `Layout`. Set the root with `app.layout(layout)` before adding widgets; nest with `app.begin(layout)` and close with `app.end()`. The browser playground keeps a vertical stretch root.

```mikasa
import { Window, Text, Rectangle, ZStack, Align, Color } from @uikit
func main() {
    app = Window::new("Layers", 480, 340)
    app.widget(Text::new("ZStack", 28, Color::white()))
    app.begin(ZStack::new(180, Align::bottom_trailing(), 12))
    app.widget(Rectangle::rounded(160, 80, Color::rgb(37,99,235), 16))
    app.widget(Text::centered("Layer", 18, Color::white(), 112, 38))
    app.end()
    app.show()
    app.wait(30000)
    app.close()
}
```

- `Color::rgb(red, green, blue)` accepts channels from 0 to 255; invalid channels produce -1 and are rejected when applied to a widget. Named helpers: `white()`, `black()`, `gray()`, `red()`, `green()`, `blue()`, `cyan()`, `orange()`, `purple()`, `yellow()`, `pink()`.
- `Align::start()`, `center()`, `end()`, `stretch()` for HStack/VStack. ZStack supports `center()`, `top_leading()`, `top()`, `top_trailing()`, `leading()`, `trailing()`, `bottom_leading()`, `bottom()`, `bottom_trailing()`.
- `Text::centered(label, size, color, width, height)` and `Rectangle::rounded(width, height, color, radius)` provide explicit sizing for layers. Use `Text::anchored` and `Rectangle::anchored`/`anchored_rounded` for native individual leaf anchors. Advanced renderer props beyond these factories still require `widget_json`.

Widget fields remain low-level accessible in current Mikasa; construct descriptors only using these factories. One-shot ownership is an API convention enforced on genuine allocated descriptors, not an isolation or anti-forgery boundary.

## Layout and composition

| Signature | Description |
| --- | --- |
| `begin(layout: Layout) -> int` | Opens a typed layout. |
| `layout(layout: Layout) -> int` | Sets the typed root before controls. |
| `end() -> int` | Closes the current layout. |
| `begin_stack(horizontal: bool, gap: int, padding: int) -> int` | Horizontal if true, otherwise vertical; gap/padding 0–256. |
| `root_layout(kind: &str, properties_json: &str) -> int` | Configure root before adding entries; Stack, HStack, VStack, ZStack. |
| `begin_hstack(properties_json: &str) -> int` | Open a real HStack; use alignment/spacing/padding. |
| `begin_vstack(properties_json: &str) -> int` | Open a real VStack. |
| `begin_zstack(properties_json: &str) -> int` | Open overlapping layers, with alignment and anchors. |
| `begin_stack_aligned(horizontal: bool, spacing: int, padding: int, alignment: &str) -> int` | HStack or VStack with checked alignment. |
| `flex_spacer(min_length: int) -> int` | Flexible Spacer fills remaining stack axis. |
| `stretch_divider(thickness: int, color: int) -> int` | Divider fills the stack cross-axis. |
| `end_stack() -> int` | Close the current container. |
| `begin_grid(columns: int, gap: int, cell_height: int) -> int` | Grid; columns 1–64. |
| `begin_scroll(width: int, height: int, gap: int) -> int` | Scrollable container. |
| `begin_list(width: int, height: int, item_height: int) -> int` | ListView container. |
| `begin_tabs(width: int, height: int, selected: int, event_id: int) -> int` | TabBar, initial index 0–63; event ID required. |
| `tab(label: &str) -> int` | Add a TabItem to a TabBar. |
| `widget_json(kind: &str, label: &str, properties_json: &str) -> int` | Validated leaf control (see property tables). |
| `begin_container(kind: &str, properties_json: &str) -> int` | Validated container (see property tables). |
| `end_container() -> int` | Close the current container (same as end_stack). |

## Anchors and positioning

Mocida stacks have three independent concepts. `alignment` in HStack/VStack aligns children along the cross-axis; `align` can also override the child's own position; `justify` distributes children along the main axis. `anchor` positions relative to the parent's edges, particularly in ZStack/layers or free layout. Anchors are resolved by the renderer, not hardcoded coordinates or inter-widget constraints.

- HStack is a row, VStack a column, ZStack overlays layers.
- `root_layout` must run before adding entries. Omitting it preserves the historical vertical Stack.
- `anchor`: center, top, bottom, left, right, topLeft, topCenter, topRight, centerLeft, centerRight, bottomLeft, bottomCenter, bottomRight. A single-axis anchor leaves the other axis at its start edge.
- ZStack `alignment` also accepts topLeading, topTrailing, bottomLeading, bottomTrailing, leading and trailing.
- `freeLayout: true` and `position: "absolute"`/fixed/sticky are full Mocida renderer options. Use anchors in overlays or explicit placements; a regular stack flows its children.
- `flex_spacer(min_length)` and `stretch_divider(thickness, color)` emit real Spacer and Divider widgets without changing the previous fixed spacer/divider methods.
- `width: "Window.width"` and `height: "Window.height"` are the two whitelisted window sizing expression tokens, not arbitrary code strings. The builder cannot evaluate custom expressions.
- `margin` and stack padding accept numbers and lists of 1–4 numbers (CSS-style); marginX/Y, paddingX/Y and edge properties override the base through Mocida layout.
- `minWidth`, `maxWidth`, `minHeight`, `maxHeight`, `aspectRatio`, `flexGrow`, `flexShrink`, `colSpan`/rowSpan are real constraint/flex/grid properties. There is no direct cross-widget C pointer anchor.

Use `VStack::fill(spacing, padding, alignment)` or `HStack::fill(...)` with `app.layout` to fill the window. `ZStack::sized(width, height, alignment, padding)` sets explicit bounds. `Anchor::top_left(margin)` (or any of the 13 positions below) accepts a uniform margin from 0 to 256. `Text::anchored(label,size,color,anchor)`, `Rectangle::anchored(width,height,color,anchor)`, and `Rectangle::anchored_rounded(width,height,color,radius,anchor)` emit native anchor properties; the simple web playground does not execute individual leaf anchors.

```mikasa
import { Window, VStack, HStack, ZStack, Text, Rectangle, Button, FlexSpacer, StretchDivider, Align, Anchor, Color } from @uikit
func main() {
    app = Window::new("Anchors", 640, 480)
    app.layout(VStack::fill(12, 16, Align::stretch()))
    app.begin(HStack::new(8, 4, Align::center()))
    app.widget(Text::new("Mikasa", 24, Color::white()))
    app.widget(FlexSpacer::new(12))
    app.widget(Button::new("Save", 110, 40))
    app.end()
    app.widget(StretchDivider::new(1, Color::gray()))
    app.begin(ZStack::sized(600, 240, Align::center(), 0))
    app.widget(Text::anchored("Top left", 16, Color::white(), Anchor::top_left(8)))
    app.widget(Rectangle::anchored_rounded(120, 60, Color::rgb(68,136,247), 12, Anchor::bottom_right(8)))
    app.end()
    if app.show() == 0 { app.wait(60000) }
    app.close()
}
```

The same builder API is available through hosted services (VM/AOT and generated Rust). Rendered layout depends on the renderer version and selected backend; strict desktop mode has a smaller preflight and may reject advanced hierarchies/props. Do not infer Win32/GTK/AppKit equivalence from a builder return value of 0. The typed [uikit_layout_state.mika](../../examples/native/uikit_layout_state.mika) fixture checks construction/errors without opening a window.


## Events and polling

| Signature | Description |
| --- | --- |
| `button_event(label: &str, width: int, height: int, event_id: int) -> int` | Button delivering ID and value 1 on click. |
| `slider_event(min: int, max: int, value: int, event_id: int) -> int` | Slider delivering an integer value on change. |
| `poll_event(timeout: int) -> int` | Next ID; 0 for no event; timeout 0–120000 ms. |
| `event_value() -> int` | Last received event value, initialized to 0. |
| `dropped_events() -> int` | Count of queue overflow since launch. |

### Actual host events

A positive, unique `eventId` enables a button click or integer slider/tab/segmented selection change. `poll_event(timeout_ms)` returns its ID (0 if no event); `event_value()` returns the last event value (1 for a click, current integer for slider, selected zero-based index for tabs/segments). Value changes are coalesced using a real MUI signal timer at 50 ms. Each window owns a separate bounded 256-event queue; `dropped_events()` reports overflow. No callback closures cross the renderer process. The host is the authority: input widgets work locally, but arbitrary text readback, live external changes, and arbitrary callback closures are not implemented. Render failures still surface through `status()`/`wait()` and `capture()`.

### Typed preferences

```mikasa
import { Window, Checkbox, RadioButton, ProgressBar, ButtonEvent } from @uikit
func main() {
    app = Window::new("Preferences", 480, 380)
    app.begin_grid(2, 10, 40)
    app.widget(Checkbox::new("Notifications", true))
    app.widget(RadioButton::new("Local", 1, true))
    app.end()
    app.widget(ProgressBar::new(64, 100, 400, 12))
    app.widget(ButtonEvent::new("Save", 400, 44, 42))
    if app.show() == 0 {
        event = app.poll_event(30000)
        if event == 42 { println("Saved") }
    }
    app.close()
}
```

## JSON properties

Use `widget_json` for advanced leaves and `begin_container` for containers, always closing with `end_container()`. JSON is validated data, not source code. Every property listed below is accepted by the builder; visual support depends on the compatible renderer.



Common properties for every kind: `id`, `width`, `height`, `x`, `y`, `opacity`. Rectangle may be a leaf or container. TabBar, SegmentedControl and NavBar accept only TabItem, Segment and NavItem respectively as children.

| Control or container | Specific properties |
| --- | --- |
| `Text` | `size`, `fontSize`, `color`, `fontFamily`, `weight`, `textAlign`, `align`, `hAlign`, `vAlign`, `wrap`, `padding`, `lineHeight`, `visibleChars`, `bold`, `italic`, `underline`, `strikethrough` |
| `Button` | `size`, `fontSize`, `background`, `hoverBackground`, `textColor`, `radius`, `borderWidth`, `fontFamily`, `weight`, `textAlign`, `bold`, `italic`, `underline`, `strikethrough`, `enabled`, `cursor`, `eventId` |
| `Input` | `value`, `placeholder`, `size`, `fontSize`, `fontFamily`, `background`, `textColor`, `placeholderColor`, `caretColor`, `selectionColor`, `borderColor`, `borderColorFocused`, `borderWidth`, `radius`, `padding`, `maxLength`, `password`, `autofocus` |
| `TextArea` | `value`, `placeholder`, `size`, `fontSize`, `fontFamily`, `background`, `textColor`, `selectionColor`, `borderColor`, `borderWidth`, `radius`, `padding`, `maxLength`, `lineSpacing`, `lineNumbers`, `cursor`, `highlight`, `wrap` |
| `Checkbox` | `value`, `size`, `background`, `checkColor`, `borderColor`, `borderWidth`, `radius`, `labelSize`, `textColor` |
| `RadioButton` | `selected`, `group`, `size`, `boxColor`, `dotColor`, `borderColor`, `borderWidth`, `labelSize`, `textColor`, `enabled` |
| `Switch` | `value`, `onColor`, `offColor`, `knobColor`, `borderColor`, `borderWidth`, `labelSize`, `textColor` |
| `Slider` | `min`, `max`, `value`, `trackColor`, `fillColor`, `knobColor`, `trackHeight`, `knobRadius`, `eventId` |
| `ProgressBar` | `value`, `max`, `trackColor`, `fillColor`, `radius`, `indeterminate` |
| `Spinner` | `radius`, `color`, `thickness`, `speed` |
| `Image` | `fillMode`, `radius` |
| `Icon` | `glyph`, `fontFamily`, `size`, `tint`, `fallback` |
| `Spacer` | `minLength` |
| `Divider` | `thickness`, `color`, `background` |
| `Link` | `href`, `size`, `fontSize`, `color`, `textColor`, `fontFamily`, `weight`, `bold`, `italic`, `underline`, `strikethrough` |
| `Video` | `fillMode`, `radius`, `repeat`, `muted`, `volume`, `autoplay` |
| `WebView` | `url`, `radius`, `borderColor`, `borderWidth` |
| `TabItem / Segment` | `symbol`, `icon` |
| `NavItem` | `value` |
| `Rectangle` | `background`, `fill`, `color`, `radius`, `radiusTL`, `radiusTR`, `radiusBL`, `radiusBR`, `borderColor`, `borderWidth`, `borderTopWidth`, `borderRightWidth`, `borderBottomWidth`, `borderLeftWidth`, `borderStyle`, `padding`, `gap`, `zIndex`, `visible` |
| `Stack / HStack / VStack / ZStack` | `orientation`, `gap`, `spacing`, `padding`, `align`, `alignment`, `justify`, `wrap`, `freeLayout`, `rowGap`, `columnGap`, `background`, `radius`, `borderColor`, `borderWidth`, `paddingX`, `paddingY`, `paddingLeft`, `paddingRight`, `paddingTop`, `paddingBottom` |
| `Grid` | `columns`, `gap`, `cellHeight`, `padding` |
| `Scroll` | `direction`, `gap`, `wheelSpeed`, `dragScroll`, `scrollbar`, `scrollbarColor`, `scrollbarTrackColor`, `scrollbarWidth` |
| `ListView` | `itemHeight` |
| `GridView` | `columns`, `cellWidth`, `cellHeight` |
| `Glass` | `background`, `radius`, `tint`, `tintOpacity`, `blur`, `refraction`, `noise`, `padding`, `gap`, `orientation`, `align`, `justify`, `visible` |
| `Dialog` | `cardWidth`, `cardHeight`, `cardColor`, `backdropColor`, `radius`, `dismissOnBackdrop`, `visible` |
| `Popup` | `background`, `radius`, `borderColor`, `borderWidth`, `padding`, `gap`, `zIndex`, `visible` |
| `TabBar / SegmentedControl` | `selected`, `background`, `selectedColor`, `selectedBackground`, `textColor`, `selectedTextColor`, `borderColor`, `borderWidth`, `radius`, `iconSize`, `fontSize`, `eventId` |
| `NavBar` | `brand`, `selected`, `background`, `titleColor`, `textColor`, `selectedTextColor`, `fontSize`, `brandSize`, `fontFamily`, `borderColor`, `borderWidth` |

### Additional shared properties

| Category | Properties |
| --- | --- |
| Layout | `anchor`, `align`, `margin`, `marginX/Y`, `marginTop/Right/Bottom/Left`, `minWidth/Height`, `maxWidth/Height`, `aspectRatio`, `flexGrow`, `flexShrink`, `grow`, `shrink`, `position`, `top`, `right`, `bottom`, `left`, `colSpan`, `rowSpan`, `gridColumnSpan`, `gridRowSpan` |
| Transforms | `scale`, `scaleX/Y`, `translateX/Y`, `transformOriginX/Y` |
| Visual compositing and local events | `overflow`, `overflowClip`, `clipRadius`, `blendMode`, `propagatingEvents`, `hoverOpacity`, `hoverScale`, `focusRingColor`, `focusRingWidth`, `backdropBlur`, `filterBlur`, `sheen`, `reflect`, `reflectHeight`, `reflectOpacity` |
| Renderer animations | `transitionMs`, `transitionEase`, `animateIn` (fadeIn, popIn, slideUp), `fadeIn`, `fadeOut` |
| Gradients | `gradientFrom`, `gradientTo`, `gradientMid`, `gradientDir` (vertical, horizontal, diagonal, diagonalAlt, radial, conic), `colors` (2–4 cores/2–4 colors) |

Text, Rectangle and Stack/HStack/VStack/ZStack have specialized two-stop gradients: use gradientFrom/gradientTo. These controls reject colors and gradientMid; Text accepts only vertical, horizontal and diagonal gradients. Additional shared widget props do not apply to structural TabItem, Segment or NavItem declarations. Insets top/right/bottom/left require position.

Link requires a label and explicit HTTP(S) href, opened by the renderer on click; Video requires an existing local file as label; WebView uses an empty label and explicit HTTP(S) URL. These controls require renderer-specific dependencies (video/webview), do not expose browser functions or text readback through the broker, and should load only trusted, authorized content. Importing @uikit does not navigate or capture.

### Values and validation

- Colors: integer RGB (0–16777215) or strings #rrggbb / #rrggbbaa.
- `id` unique per window, 1–128 bytes, ASCII alphanumeric, _ and -.
- Dimensions: 1–8192 (or the exact width/height Window tokens); coordinates and zIndex -8192–8192; opacity 0–1.
- Text: UTF-8 strings up to 4096 bytes, no NUL. Image paths and icon/fallback file properties must resolve to local files.
- For Input use an empty label and placeholder/value JSON. TextArea uses initial label when value is absent.
- Slider values: -1000000–1000000, min < max; events require integers. Selection: integer 0–63; ProgressBar: 0 <= value <= max, max > 0.
- `orientation`: horizontal, vertical; `direction`: horizontal, vertical, both; `align`: start, center, end, stretch; `justify`: start, center, end, spaceBetween.
- `textAlign`: left, center, right; `weight`: normal, bold, light, medium, semibold; `cursor`: default, pointer, text.
- `fillMode`: none, stretch, scale, tile, center, fit, fitwidth, fitheight, cover. TextArea wrap: word, none, char; Text also accepts fit/ellipsis; Stack wrap is boolean.
- Each JSON object: up to 16384 bytes and 32 properties, no arbitrary onClick code.

## Limits and errors

Builder operations return 0 on success. Handle errors before proceeding. Each window accepts up to 256 entries, depth 16 and an event queue of 256. Up to 16 simultaneous windows. Handles belong to the creating thread; close explicitly. The renderer can access host resources: only run trusted apps.

| Code | Meaning |
| --- | --- |
| -1 | Host I/O or renderer failure |
| -2 | Invalid handle |
| -3 | Invalid input or unsupported value |
| -7 | Invalid state (unclosed containers, already running, etc.) |
| -11 | Capacity exceeded |
| -12 | Timeout |

Event IDs must be unique per window: 1–2147483647. `show()` confirms process startup only, not rendering; use status/wait. `capture()` requires a new path, complete PNG and builder state; validate the result.

## Coverage and integration limits

| Mocida capability | Hosted @uikit | Limit |
| --- | --- | --- |
| Static controls and layout | Builder and documented properties above | Rendering depends on backend and Mocida version. |
| Static Scene3D | Typed strict-native builder | Advanced/map profiles require matching D3D12 renderer. |
| Cross-widget pointer anchors, HWND, GPU/custom Canvas | Not transported by broker | Use declarative MocidaUI or low-level host linkage. |
| Gestures, keyboard, FileDrop, live text, arbitrary callbacks/timers | Not returned by current protocol | Events limited to button, integer slider and tab/segment selection. |
| WebView and video | Static configuration when renderer supports it | No DOM/JS bridge, media control or external callbacks. |
| SignalBridge | Integer, boolean and text signals, by ID or name | [Hosted SignalBridge guide](native-uikit-signal.md); same ordinary API on all five routes. |
| desktop_glass | Managed Windows desktop glass via `DesktopGlass` | Native AOT with a compatible glass host; same API on complementary backends. |
| Strict Win32/GTK/AppKit route | A subset of documents passes native preflight | Configure compatible renderer/backend; builder is not proof of native GUI. |

The full MUI surface also supports dynamic trees, views/imports, reactivity, commands and specialized events; for these capabilities use a real MUI document or a linked host. Unsupported properties do not become implemented by documentation.

## SignalBridge (Native AOT and other backends)

With the compatible **mui-signal-host** renderer, declare signals with the methods above. `bind(window,id)` selects a signal; `get_i32()` returns a SignalRead with `ok()`, `status()` and `value()`; `set_i32(value)` returns status 0 only after the renderer acknowledges the live update. This bridge uses typed IPC, not a simulated local value or a Rust borrowed pointer. [Full configuration, protocol and limits](native-uikit-signal.md).

Use `get_bool()` and `set_bool(value)` for 0/1 signals. `get_string()` returns a `SignalText` with `ok()`, `status()`, `text()` and `close()`; no Buffer import is needed. `set_string(value: &str)` sends up to 4096 UTF-8 bytes. `get_string_into(out: Buffer)` remains an Astra-profile alternative. `bind_named(window, name)` on `SignalBridge` or `bind(window, name)` on `NamedSignalBridge` offers the same methods for named signals. Release the bound name with `close()` without closing the window.

**Validation:** 29 numbered-signal and 26 named-signal checks passed with identical source on hosted Native AOT, VM, owned VM, JIT and generated Rust. The test host verifies real IPC, not GUI pixels.

### Named signals in an existing MUI file

Use `Window::open_mui("panel.mui")`, check `valid()`, then call `show()`. The renderer loads the tree from the file instead of rebuilding it from the builder. Do not use builder methods to modify this external tree. Use a trusted file and a renderer implementing the named-signal commands (`GETN`, `SETN`, `GETSN`, `SETSN`); opening the file does not prove those commands work. PNG capture is unavailable on this route.

| Signature | Behavior |
| --- | --- |
| `get_named_i32(name: &str) -> SignalRead` | Read a declared integer signal; check `ok()` before using `value()`. |
| `set_named_i32(name: &str, value: int) -> int` | Set a signed i32; zero only after renderer acknowledgement. |
| `get_named_string(name: &str) -> SignalText` | Read managed text; check `ok()` and release with `close()`. |
| `get_named_bool(name: &str) -> bool` | Read a 0/1 boolean; check the integer result to distinguish failure. |
| `set_named_bool(name: &str, value: bool) -> int` | Write a boolean and return an acknowledged status. |
| `get_named_string_into(name: &str, out: Buffer) -> int` | Astra Buffer alternative; returns bytes written or a negative error. |
| `set_named_string(name: &str, value: &str) -> int` | Send up to 4096 UTF-8 bytes; zero after acknowledgement. |

Names are 1–64-byte ASCII identifiers starting with a letter or `_`. Check statuses; an unknown signal fails explicitly. A compatible renderer is required. [SignalBridge setup and examples](native-uikit-signal.md).

## Advanced in-process Mocida integration

A Rust-backed project with `syntax = "rust"` can import the **real** Mocida
host APIs:

```mikasa
import { SignalBridge } from @uikit
func void update(bridge: &mut SignalBridge<'_>) {
    bridge.set_i32("count", bridge.get_i32("count") + 1)
}
```

On Windows, with the Mocida `desktop-glass` Cargo feature enabled:

```mikasa
#[cfg(windows)]
import { desktop_glass } from @uikit
```

These imports translate to Rust `use mui_runtime::native::{...};` and require
the project's matching Mocida source/SDK. Declare the dependency explicitly in
`properties.kson`, adjusting the path to your checkout:

```kson
syntax = "rust"
$dependencies
    mui-runtime = { path = "../mocida/mocida-rs/mui-runtime", features = ["desktop-glass"] }
```

`SignalBridge<'_>` is borrowed by the synchronous Mocida host's
`native::Options::on_tick` callback. It reads and writes real live signals
(`get`, `get_i32`, `set`, `set_i32`, `keep_animating`); do not manufacture
one or retain the borrowed reference after the callback. `desktop_glass` is
Mocida's Windows-specific live-desktop glass module (not the ordinary window
backdrop setting). It works with the real application's HWND and uses desktop
capture; only activate it for a user-authorized, trusted desktop experience.
Importing the module does not capture anything. It is not available without
the compatible Windows dependency and its feature enabled.

The `Window` builder documented here is a different, subprocess-backed
service profile. Its bounded renderer event protocol cannot pass an HWND,
a mutable borrowed host reference or its callback across the process boundary.
These low-level borrowed APIs are separate from the normal `SignalBridge` and `DesktopGlass` APIs, and have no
SDL or synthetic fallback; a Cargo project must supply the compatible
native renderer dependency. Conversely, the hosted builder is not implicitly
aliased to the in-process API in Rust code.

| Real API | Description |
| --- | --- |
| `get(name: &str) -> Option<&str>` | Borrow a signal value, or None. |
| `get_i32(name: &str) -> i32` | Parse integer; 0 when missing or invalid. |
| `set(name: &str, value: impl Into<String>)` | Change text signal in the host. |
| `set_i32(name: &str, value: i32)` | Change integer signal. |
| `keep_animating()` | Keep composed animation timer alive for the next frame. |
| `desktop_glass::follow(window: isize, on_change: fn())` | Follow real HWND; requires Windows module. |
| `desktop_glass::stop()` | Stop following. |
| `desktop_glass::regions() -> Vec<Region>` | Glass regions published by the host. |
| `desktop_glass::backdrop() -> Option<Backdrop>` | Backdrop when available. |

See [Mocida host source](https://github.com/liy77/mocida/blob/main/mocida-rs/mui-runtime/src/native.rs) and the [desktop_glass module](https://github.com/liy77/mocida/blob/main/mocida-rs/mui-runtime/src/native/desktop_glass.rs) for lower-level capture/painting APIs belonging to the renderer, not the Window builder.

## Reproducible screenshot

The repository example [uikit_window.mika](../../examples/native/uikit_window.mika) captures a 580 × 440 PNG with actual text, button, rectangle, counter, switch, slider and input. Use a fresh working directory without uikit-preview.png, and the configured native renderer. [Open the Windows Direct3D12 capture](https://liy77.github.io/mikasa/assets/uikit-preview.png).

```sh
mikasa run --services examples/native/uikit_window.mika
```

Validation on 24 December 2026, Windows x86-64 Direct3D12: VM, hosted AOT PE and generated Rust each ran the same example with 15 successful checks and produced byte-identical PNGs (14,207 bytes; SHA-256 `8033417c721eda04752436c8d84ec048acf28c7eee51c71c57801bffc4ea4c70`). This is rendering correctness evidence, not a performance result or a test of other renderers.

The screenshot route includes renderer startup, GPU initialization, eight frames, PNG encoding and host cleanup; this is not a pure widget throughput benchmark. No speedup over Rust or Blood is asserted without matched measurements.

The programmatic surface covers common Mocida widgets. Arbitrary animation/scene APIs, live layout reconfiguration after show(), callback closures into Mikasa, and text readback are not exposed. Integer signal changes require the dedicated SignalBridge renderer. For these features use the existing MocidaUI renderer/host API. The counter, switch and slider interact within the native widget tree; they do not simulate callback results in Mikasa.

[Typed dashboard](../../examples/native/uikit_dashboard.mika) · [Exact historical screenshot fixture](../../tests/fixtures/uikit_dashboard_benchmark.mika) · [Interactive event fixture](../../examples/native/uikit_events.mika).

[Open the real expanded dashboard screenshot](https://liy77.github.io/mikasa/assets/uikit-dashboard.png) (640 × 620, Windows Direct3D12).

Expanded control validation (2026-12-25, Windows x86-64): 22 builder checks on VM, owned VM and AOT PE; 24 dashboard checks with byte-identical PNG across VM, owned VM, PE, WSL ELF with Windows broker and generated Rust. `scripts/test-uikit-events.ps1` drives Mocida’s hidden renderer automation (`MOCIDA_SCRIPT`) without moving the system pointer: button 42/1, slider 43/82, tab 44/1 on VM, owned VM and PE. The script does not assert the UI backend; these event results and Direct3D12 captures are not evidence of a Win32 UI without SDL. JIT was not executed in this round.

![Real MocidaUI dashboard capture](https://liy77.github.io/mikasa/assets/uikit-dashboard.png)

## Live desktop glass overlay (Windows)

Use the managed `DesktopGlass` class or compatibility constructor
`desktop_glass` from `@uikit`:

```mikasa
import { DesktopGlass } from @uikit
func main() {
    glass = DesktopGlass::new(80,120,420,140)
    glass.radius(24)
    if glass.show() == 0 { glass.wait(5000) }
    println(glass.status())
    glass.close()
}
```

This is a separate app-owned, click-through Win32 layered overlay at a fixed
screen rectangle in physical pixels. It does not attach to arbitrary existing
windows, replace the ordinary `Window` renderer, or expose native HWNDs or
captured desktop pixels. It follows the desktop behind **only its own overlay**
using Mocida's Windows.Graphics.Capture desktop_glass implementation and the
actual refractive material paint. Frames stay in the renderer process; the
Mikasa guest receives only status. The renderer acknowledges show only after a
real captured backdrop is painted and UpdateLayeredWindow succeeds. No SDL
fallback, opaque approximation, or simulated success is accepted.

The `mui-glass-host` source is available as a [reproducible patch for Mocida 2ef7eaa](../../scripts/mocida-desktop-glass-host-2ef7eaa.patch); verify with `git apply --check` and build the compatible renderer separately:
`cargo build -p mui-dev --release --features native-desktop-glass --bin mui-glass-host`
from the Mocida Rust workspace. Set `MUI_GLASS_HOST_BIN` to its executable,
or place it next to the SDK, under `MOCIDA_RS_DIR/target/release`, or on PATH.
`available()` checks the Windows platform and executable presence, not capture
permission or first-frame readiness. The primary route is native service-backed AOT; the same API is available on VM, owned VM, optional JIT and generated Rust. The Windows host cross-check passes. The same unsupported-host fixture passed on all five routes. Actual capture/presentation in a Windows session still needs validation. Standalone
freestanding AOT cannot launch GUI processes. Linux/macOS hosts return -13
even if an executable is configured. Windows requires a supported graphics
capture session and an eligible live backdrop; absent/blocked capture fails
explicitly. A Windows-hosted broker may serve a guest artifact only on the
actual Windows host.

Coordinates must be -32768..32767, dimensions 1..2048 with at most 1,048,576
pixels, radius 0..half the smaller dimension, and at most four configured
glass overlays per UI execution. `radius(value)` is configurable only before show.
`status()`: 0 configured, 1 renderer running after first presentation, 2
closed normally, -1 renderer failure, -2 invalid/stale handle, -3 invalid
geometry, -7 invalid state, -11 capacity, -12 timeout, -13 unsupported/host
absent. `wait(ms)` uses the ordinary UIKit time limit; it returns -12 if the
renderer remains live. Close explicitly or on execution cleanup; the host
lifetime is tied to the parent pipe. Pixels are never returned by this API.
The existing direct Rust import of Mocida's actual in-process desktop_glass
module remains a separate Rust host interface.

## Native Scene3D viewports

Programmatic 3D uses Mocida's actual Scene3D declarations and its **strict**
native desktop graphics host, not a flat picture, browser mock or SDL
fallback. The guest builds a typed scene; the external Mocida renderer
owns the GPU context and presents the viewport.

```mikasa
import { Window, Scene3D, Camera3D, Material3D, Shadow3D, Color } from @uikit

func main() {
    window = Window::new("Native light",640,480)
    scene = Scene3D::with_shadows(320,Color::rgb(20,27,42),Shadow3D::planar())
    _camera = scene.camera(Camera3D::new(0,-80,0,0,-18,100))
    _floor = scene.plane(0,45,-295,295,Material3D::new(Color::rgb(156,169,190)))
    _cube = scene.cube(-20,-5,-235,70,Material3D::caster(Color::rgb(241,94,69)))
    _light = scene.directional_light(550,1000,350,75,Color::rgb(255,248,232),true)
    _attach = window.add_scene(scene)
    status = window.show()
    if status == 0 { _wait = window.wait(120000) } else { println(status) }
    _close = window.close()
}
```

Run the [complete example](../../examples/native/uikit_scene3d.mika) with
`mikasa run --services examples/native/uikit_scene3d.mika`. Configure
`MUI_DEV_BIN` to a compatible `mui-dev` built with `native-scene3d`. The
builder is also accessible on VM, owned VM, JIT and generated Rust.
Freestanding AOT cannot open the renderer.

| Operation | Typed API |
| --- | --- |
| Perspective / 2.5D | `Scene3D::new(height,background)` (unlit perspective); `with_shadows(height,background,mode)`; `scene_25d(height,background,mode)` |
| Static camera | `scene.camera(Camera3D::new(x,y,z,yaw,pitch,zoom_percent))`. Mocida coordinates are Y-down; angles degrees; zoom 2–1000% |
| Geometry and material | `cube(x,y,z,scale,material)`, `pyramid(x,y,z,scale,material)`, `plane(x,y,z,scale,material)` with position/scale and `Material3D::new(color)` or `caster(color)`; `mesh(shape,x,y,z,scale,yaw,pitch,roll,material)` |
| Models and textures | `model(path,x,y,z,scale,material)`, `textured_model(obj,png,x,y,z,scale,material)`. Trusted local regular OBJ/GLB (8 MiB each) and OBJ albedo PNG (2 MiB); total 16 MiB per scene/window, decoded/validated by Mocida. The host stages checked copies with generated filenames and cleans them up. |
| Lighting | `directional_light(dx_milli,dy_milli,dz_milli,intensity_percent,color,casts_shadow)`; `point_light(x,y,z,radius,intensity_percent,color,casts_shadow)`; `spot_light(x,y,z,dx_milli,dy_milli,dz_milli,radius,angle,intensity_percent,color,casts_shadow)`. Direction 1000 = 1.0; intensity 100 = 1.0. |
| Advanced surface / postFX | `Material3D::pbr(color,roughness_percent,metallic_percent,opacity_percent,casts_shadow)`; `post_process(bloom,threshold,exposure,tone_map,ssao,ssr,focus,dof)` percentages except focus (world units). Windows D3D12 advanced profile, not a promise of complete PBR. |
| Lifetime | `status()` / `valid()`: 0 editable/incomplete, 1 attachable; `add_scene(scene: Scene3D)` consumes draft on success (0). `scene.close()` discards unattached draft. Failed operations preserve the draft. Up to 16 drafts, 8 viewports/window, 128 scene declarations, 8 lights. |

### Select a shadow technique explicitly

- `Shadow3D::none()`: unlit opaque geometry.
- `Shadow3D::planar()`: one static directional shadow-casting light, one
  unrotated horizontal receiver plane, at least one opaque primitive caster.
  Do not confuse the GPU-depth-tested projected geometry with shadow mapping.
  This is the bounded native D3D12/Metal/Vulkan path.
- `Shadow3D::dynamic()`: Win32/D3D12 advanced shading; point/spot lights,
  multiple lights or advanced material/effects explicitly trigger the
  extended path. Dynamic shadows are the Mocida BVH ray technique, not maps.
- `Shadow3D::maps()`: Windows/D3D12 directional depth map using the matching
  upstream map-capable renderer. Declare the first light with
  `scene.directional_shadow_map(dx_milli,dy_milli,dz_milli,intensity_percent,color,size,bias_micros,pcf_radius,strength_percent)`.
  Size 256/512/1024/2048; depth bias 0–20000 millionths (1000 = .001),
  PCF radius 0–3, strength 0–100%. One map light; no other light can cast
  shadows. One direct primary viewport in default layout only. Old MUI host
  builds do not understand these new properties: strict mounting must fail
  rather than substituting planar/BVH or SDL. The separate SDL Vulkan
  `MOCIDA_VSM` feature is not this native depth map and is not enabled.

Directional depth map example: [uikit_shadow_map.mika](https://github.com/liy77/mikasa/blob/main/examples/native/uikit_shadow_map.mika). The matching implementation uses bounded CPU depth rasterization and D3D12 GPU PCF sampling, not the SDL Vulkan virtual atlas or a GPU depth-rendering pass. The updated renderer is required; do not assume the currently packaged SDK supports it without verification. See the [matching Mocida scene](https://github.com/liy77/mocida/blob/main/mui/examples/native_scene3d_shadow_map.mui).

`show()` on programmatic Scene3D passes `--ui-backend native` and waits for
the native host readiness message. It does not treat an arbitrary spawned
process as success. Map-capable host must report readiness only after map and
first-frame submission. Linux/macOS reject advanced/map profiles with -13,
invalid options -3, invalid handles -2, illegal scene state -7, capacity -11,
and renderer launch/readiness failure -1. Strict 3D currently cannot combine
the SignalBridge renderer or legacy hidden PNG capture: those transports
return errors rather than a fallback. No raw HWND/device/texture handles.
Animation, custom shader files, and general dynamic geometry updates remain
declarative/low-level extensions; this typed builder is static.

Source authority:
[Mocida native Scene3D host](https://github.com/liy77/mocida/blob/1dce82437695893e283daba47b5fb13ce3d1e860/mocida/docs/NATIVE_SCENE3D_HOST.md),
[MUI native scene lowering](https://github.com/liy77/mocida/blob/1dce82437695893e283daba47b5fb13ce3d1e860/mocida-rs/mui-runtime/src/native/scene.rs),
and [separate virtual shadows](https://github.com/liy77/mocida/blob/1dce82437695893e283daba47b5fb13ce3d1e860/mocida/docs/VIRTUAL_SHADOWS.md).
Builder/serialization tests are not screenshots or GPU render measurements;
real hardware map/PCF presentation must be tested in a matching Windows
renderer session.

### Typed nested containers

`Grid::new(columns,gap,cell_height)`, `Scroll::new(width,height,gap)`,
`ListView::new(width,height,item_height)` and
`TabBar::new(width,height,selected,event_id)` produce reusable nested layouts.
Pass these to `app.begin(layout)` and close with `app.end()`.
`TabItem::new(label)` is a one-shot descriptor used inside a TabBar.
The root `app.layout(...)` still accepts HStack, VStack or ZStack only.
These factories use the existing checked Mocida document-builder routes;
renderer availability and platform support still apply.

## Event loop helpers

- `try_poll_event()` calls `poll_event(0)` and returns the same event ID or status without waiting.
- `progress_percent(value, width, height)` uses a maximum of 100. Values outside 0–100 return `-3`.
