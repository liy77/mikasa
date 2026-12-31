# MocidaUI (MUI) guide

[Português (Brasil)](../pt-br/mui.md)

> Updated: 2026-11-24<br>
> Covers `.mui` and `.mika` documents with `view` or `App()`, the Astra GUI host, and the mocida runtime. **Mikasa** is the language, **Astra** is the VM and GUI, and **MocidaUI** is the UI layer. The legacy `.crs` and `.crm` extensions still work.

## What is MocidaUI?

MocidaUI is the declarative UI layer for mocida. A file is a MUI document if:

- It has a `.mui` extension, **or**
- It has a `.mika` extension and declares `view` or `App()` (`source_is_mui`).

Otherwise, a `.mika` file is transpiled or interpreted as plain Mikasa.

| Command | Behavior |
| --- | --- |
| `mikasa run --backend rust foo.mui` | Development rendering through `mui-dev`; the portable crate never links mocida. |
| `mikasa -c [-r] [-b] foo.mui` | M5 code generation creates a Cargo project in `<out>/mui/`. |

Astra GUI (`astra-gui/`) is a **separate host**. It parses `astra.mika`, links mocida and `mui-runtime`, and injects signals from the backend.

## Anatomy of a document

```mika
App() {
  name: "Astra"
  width: 1120
  height: 740
  minWidth: 800
  minHeight: 560
  background: #1C1C1E
  mainContent: AstraApp
  host: "."
}

view AstraApp() {
  mut nav = signal(0)
  // …
  Stack(orientation: horizontal, align: stretch, …) { … }
}
```

- `App()` configures the window (`window_config`).
- `view Name(params…)` declares a reactive tree, using `signal` and rebuilding when `take_dirty` reports changes.
- Available widgets include `Stack`, `Rectangle`, `Text`, `TextArea`, `Input`, `Image`, `Switch`, and `Button`.

## Layout and runtime caveats

- `Stack.align` controls the cross axis; `Stack.justify` controls the main axis.
- `align: stretch` is **not** valid. To pin an item to the left in a stretched column, set an explicit `width:` and use `justify: start`.
- Resizing is **host-driven**: poll `UIApp_GetWidthG/HeightG` and rebuild.
- Button colors must be literals. Using `if/else` in `background:` or `textColor:` falls back to the default blue. Use two buttons with literal colors instead.
- A child `if` branch accepts `==`, `!=`, `<`, `<=`, `>`, `>=`, `!`, `&&`, `||` and parentheses, such as `if account == 1 && step != 0 { … }`.
- `Input` and `TextField` are single-line. For multiline input, use `TextArea`.
- `renderer: vulkan` fails on macOS. Leave the setting out to use Metal.

## Assets (`mocida://`) and `Icon`

`Image("mocida://…")` resolves only if the host registered an **absolute** path:

```rust
mocida::bundle::set("mocida://icon", "/abs/path/to/app.png");
```

For UI icons, prefer the **`Icon`** component (mocida's `UIIcon`):

```mika
// SF no Apple; PNG em Android/Windows/Linux (obrigatório fora da Apple)
Icon("play.fill", fallback: "mocida://icons/play.png", size: 18, tint: #FFFFFF)
Icon("sf://folder.fill", fallback: "mocida://icons/folder.png", size: 16, tint: #98989D)
Icon(source: "mocida://logo.png", size: 24)         // imagem (todas as plataformas)
Icon(glyph: "⌘", fontFamily: "SF Pro Text", size: 16, tint: #F5F5F7)  // glifo de fonte
```

**Apple only:** bare names such as `play.fill` and `sf://…` resolve through AppKit's `NSImage systemSymbolName`. **Android, Windows, Linux and web:** SF Symbols are unavailable. Use a PNG or `mocida://` resource in `fallback:`, or a built-in alias from `UIIcon_ResolveSourceEx` (for example, `play.fill` maps to `mocida://icons/play.png`). With neither a fallback nor an alias, the runtime tries `mocida://icons/<name>.png`.

`app.bundle` accepts paths relative to the current working directory. After `load_manifest`, Astra GUI always re-registers them as absolute paths.

## Headless mode and screenshots

The mocida C toolkit already provides these controls:

| Environment variable | Behavior |
| --- | --- |
| `MOCIDA_WINDOW_HIDDEN=1` | Create a hidden window; `ShowWindow` does nothing and the app runs in the background on macOS. |
| `MOCIDA_SHOT_FRAME=N` and `MOCIDA_SHOT_PATH=file.png` | Save frame N as a PNG. |
| `MOCIDA_SCREENSHOT_DIR=…` | Set the device simulator's screenshot directory. |
| `MOCIDA_WINDOW_MINIMIZED=1` | Start minimized. |
| `MOCIDA_WINDOW_DISPLAY=N` | Center the window on display N, with numbering starting at 1. |

To capture the next frame programmatically, call `UIWindow_RequestShot(path)`.

Astra GUI exposes these controls on the command line:

```sh
# Usuário normal — janela em primeiro plano
astra gui

# Agente / CI — sem foco, captura e sai
astra gui --headless --shot /tmp/astra.png --shot-frame 8
# ou:
ASTRA_GUI_HEADLESS=1 ASTRA_GUI_SHOT=/tmp/astra.png astra gui
```

`--shot` implies headless mode. The host calls `UIApp_CloseG` after capturing the requested frame.

## Text and signals

- Prefer `Text(name)` or `Text(format("v{}", name))` for live string signals. Some parse paths can drop the interpolated portion of `"v${name}"`, leaving only the static `"v"`.
- mocida provides `SegmentedControl`, but destroying one during a structural rebuild (`UIApp_SetChildren`) currently causes a crash. Use ModeChip-style stacks for now.

## Design language (Apple HIG)

The reference `astra.mika` follows the macOS Human Interface Guidelines in dark mode:

| Token | Value | Use |
| --- | --- | --- |
| Background | `#1C1C1E` | `systemBackground` |
| Sidebar / elevated | `#2C2C2E` | Secondary grouped background |
| Card / field | `#3A3A3C` | Tertiary fill |
| Separator | `#38383A` | Hairline |
| Label | `#F5F5F7` | Primary label |
| Secondary label | `#98989D` | Captions |
| Accent | `#0A84FF` | systemBlue (dark) |
| Destructive / Run | `#0A84FF` (primary) | Call to action |
| Radius | 8–12 | Controls; 10 for sidebar rows |
| Font | `SF Pro Text` | Body; use Display only for large headings |
| Spacing | 8 / 12 / 16 / 20 | HIG spacing rhythm |

Avoid neon red for selection, excessive pills, glows, and unnecessary nested cards. Use one navigation column and one content pane.

## Host pipeline

```
astra.mika ──parse──► mui-syntax AST
                 │
                 ▼
           mui-runtime::build_view_seeded
                 │
                 ▼
           mocida App (SDL3 / Metal)
                 ▲
        on_tick: dirty / resize / hot-reload / backend I/O
```

**Built-in Astra playground:** `backend.mika` generates `src/backend_gen.rs`, which contains logic without mocida. The Rust host handles the window, interpreter I/O, file dialogs, and curl-based updates.

**External apps (MoonLight, etc.):** Set `ASTRA_MUI_PATH=/path/app.mika` to make `astra-gui` load the UI and have Astra **interpret** the accompanying `backend.mika` (`gui_seed`, `gui_watch`, `gui_on`, and `gui_poll`). The app does not need Rust code.

## Formatting

`mikasa format` tidies `.mui` files and `.mika` files that hold a MocidaUI document.

```sh
mikasa format ui/app.mui      # rewrite one file
mikasa format ui              # every .mui and .mika file below ui/
mikasa format --check ui      # exit 1 if a file would change
mikasa format --stdout app.mui
```

- Blocks are indented by two spaces, and spacing around `,`, `:` and operators is normalized. Runs of blank lines become one.
- A property list longer than 120 columns is split into one property per line. Properties separated only by line breaks stay on separate lines.
- Comments, strings, colors and keywords are copied unchanged. Line breaks inside handlers, CRLF line endings and a byte order mark are kept.

The formatter only changes whitespace and checks that the result parses to the same document. If a layout would change it, the original line breaks are kept or only the indentation is adjusted. A file with unbalanced brackets, an unterminated string or comment, or one that cannot be formatted safely is reported and left unchanged, and the command exits with 1.

## Editor support (mui-lsp)

`mui-lsp` serves `.mui` files and the `.mika` files that declare a `view` or `App`. Other `.mika` files are left to `mikasa-lsp`. The `editors/vscode-mui` extension uses `mui.lsp.path` or discovers `mui-lsp` beside the Mikasa server, in `$MIKASA_PATH/bin`, in `~/.mikasa/bin` or on `PATH`.

- **Hover** describes widgets, their props, enum members, local views and view bindings.
- **Completion** offers the props of the enclosing widget, the parameters of local and imported views, and the names bound in the current view.
- **Go to definition** jumps to local views, view bindings and views imported from other `.mui` files.
- The catalog includes `Glass`, `MouseArea`, `GestureArea`, `SegmentedControl`, `TabBar`, `NavBar`, `Icon`, `Link`, `Ring`, `Video` and `WebView`, plus runtime aliases such as `Box` and `Radio`.

## References

- [M5 structural code generation](../superpowers/specs/2026-06-17-mui-structural-codegen-design.md)
- [Astra GUI host README](../../astra-gui/README.md)
- [Astra backlog](../TODO-astra.md)
