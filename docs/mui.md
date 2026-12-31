# MocidaUI (MUI) guide

> Date: 2026-11-24
> Scope: `.mui` / `.mika` documents with `view` or `App()`, the Astra GUI host, and the mocida runtime. Branding: **Mikasa** (language), **Astra** (VM and GUI), and **MocidaUI** (UI). Legacy `.crs` / `.crm` files can still be opened.

## What it is

MocidaUI is mocida's declarative UI. A file is an MUI document if:

- Its extension is `.mui`, **or**
- Its extension is `.mika` and it declares `view` or `App()` (`source_is_mui`).

Otherwise, a `.mika` file is transpiled or interpreted as plain Mikasa.

The toolchain has two entry points:

| Command | Effect |
| --- | --- |
| `mikasa run --backend rust foo.mui` | Renders for development via `mui-dev` without linking mocida into the portable crate |
| `mikasa -c [-r] [-b] foo.mui` | M5 code generation writes a Cargo project to `<out>/mui/` |

Astra GUI (`astra-gui/`) is a **separate host**. It parses `astra.mika`, links mocida and `mui-runtime`, and injects backend signals.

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
- `view Name(params…)` defines a reactive tree using `signal` and a rebuild in `take_dirty`.
- Widgets include `Stack`, `Rectangle`, `Text`, `TextArea`, `Input`, `Image`, `Switch`, and `Button`.

## Layout and runtime caveats

- `Stack.align` controls the cross axis; `Stack.justify` controls the main axis.
- `align: stretch` is **not** valid. To pin to the left in a stretching column, set an explicit `width:` and `justify: start`.
- Resizing is **host-driven**: poll `UIApp_GetWidthG/HeightG` and rebuild.
- `Button` colors must be **literals**. `if/else` in `background:` or `textColor:` falls back to blue. Prefer two buttons with literal colors.
- A child `if` branch accepts `==`, `!=`, `<`, `<=`, `>`, `>=`, `!`, `&&`, `||` and parentheses, such as `if account == 1 && step != 0 { … }`.
- `Input`/`TextField` are single-line; use `TextArea` for multiple lines.
- `renderer: vulkan` fails on macOS; omit it to use Metal.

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

**Apple only:** a bare name (`play.fill`) or `sf://…` uses AppKit's `NSImage systemSymbolName`. **Android, Windows, Linux, and web:** SF Symbols are unavailable. Use `fallback:` (PNG or `mocida://`), or the built-in map in `UIIcon_ResolveSourceEx` (`play.fill` maps to `mocida://icons/play.png`, for example). If neither a fallback nor a map entry exists, the runtime tries `mocida://icons/<name>.png`.

`app.bundle` accepts paths relative to the current working directory. In Astra GUI, the host always re-registers absolute paths after `load_manifest`.

## Headless mode and screenshots (mocida)

The C toolkit already provides this functionality:

| Environment variable | Effect |
| --- | --- |
| `MOCIDA_WINDOW_HIDDEN=1` | Creates a hidden window; `ShowWindow` is a no-op, and macOS uses a background app |
| `MOCIDA_SHOT_FRAME=N` and `MOCIDA_SHOT_PATH=file.png` | Saves frame N as PNG |
| `MOCIDA_SCREENSHOT_DIR=…` | Sets the destination for device simulator screenshots |
| `MOCIDA_WINDOW_MINIMIZED=1` | Starts minimized |
| `MOCIDA_WINDOW_DISPLAY=N` | Centers on display N (one-based) |

The programmatic API is `UIWindow_RequestShot(path)` (the next frame).

Astra GUI exposes these options from the command line:

```sh
# Usuário normal — janela em primeiro plano
astra gui

# Agente / CI — sem foco, captura e sai
astra gui --headless --shot /tmp/astra.png --shot-frame 8
# ou:
ASTRA_GUI_HEADLESS=1 ASTRA_GUI_SHOT=/tmp/astra.png astra gui
```

`--shot` implies headless mode. The host calls `UIApp_CloseG` after capturing the frame.

## Text and signals

- Prefer `Text(name)` or `Text(format("v{}", name))` for live string signals. A literal `"v${name}"` can drop the interpolated portion in some parse paths, leaving the static `"v"`.
- `SegmentedControl` exists in mocida, but destroying it on structural rebuild (`UIApp_SetChildren`) currently crashes. Keep ModeChip-style stacks for now.

## Design language (Apple HIG)

The reference `astra.mika` follows the macOS HIG in dark mode:

| Token | Value | Use |
| --- | --- | --- |
| Background | `#1C1C1E` | `systemBackground` |
| Sidebar / elevated | `#2C2C2E` | Secondary grouped |
| Card / field | `#3A3A3C` | Tertiary fill |
| Separator | `#38383A` | Hairline |
| Label | `#F5F5F7` | Primary |
| Secondary label | `#98989D` | Captions |
| Accent | `#0A84FF` | systemBlue (dark) |
| Destructive / Run | `#0A84FF` (primary) | Primary action |
| Radius | 8–12 | Controls; 10 for a sidebar row |
| Font | `SF Pro Text` | Body; use Display only for large headings |
| Spacing | 8 / 12 / 16 / 20 | HIG spacing |

Avoid neon red for selection, excessive pills, glow, or unnecessarily nested cards. Use a navigation column and a content panel.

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

**Built-in Astra playground:** `backend.mika` generates `src/backend_gen.rs` for logic without mocida. The Rust host handles only the window, interpreter I/O, file dialogs, and update downloads through curl.

**External apps (MoonLight, …):** `ASTRA_MUI_PATH=/path/app.mika` makes `astra-gui` load the UI and the sibling `backend.mika`, **interpreted by Astra** (`gui_seed` / `gui_watch` / `gui_on` / `gui_poll`). No Rust is required in the app.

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

- Historical GUI specification: [2026-06-22 design](./superpowers/specs/2026-06-22-alloy-gui-design.md)
- M5 code generation: [`docs/superpowers/specs/2026-06-17-mui-structural-codegen-design.md`](./superpowers/specs/2026-06-17-mui-structural-codegen-design.md)
- Host README: [`astra-gui/README.md`](../astra-gui/README.md)
- Backlog: [`docs/TODO-astra.md`](./TODO-astra.md)
