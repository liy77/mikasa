---
name: mocidaui-programming
description: Author and debug MocidaUI .mui views or Mikasa files with App()/view, including declared components, signals, assets, and local or web rendering. Not for generic HTML, plain Mikasa CLI programs, or compiler internals.
---

# Build a MocidaUI view

Work from the user's existing host and UI file. A `.mui` document, or a
`.mika` declaring `App()` or a `view`, is a UI entry point rather than an Astra
native CLI program. `App()` describes the window and chooses a `mainContent`
view. Keep app behavior in the real host or a separate logic module whenever
the project already has one. Use [preview.mui](examples/preview.mui) for the
smallest standalone UI shape.

| Verification | What it demonstrates |
| --- | --- |
| `mikasa check app.mui` | Parser diagnostics, not rendering |
| `mikasa fmt app.mui --stdout` | Formatting without writing the source |
| `mikasa run app.mui` | Local dev renderer with `mui-dev` or the app's native host |
| `mikasa build app.mui` | Generated Rust project under `dist/mui/` for static views; requires a discoverable Mocida Rust workspace |
| `mikasa build app.mui --release` | Build with the Mocida SDK/runtime and Rust |
| `mikasa build app.mui --web` | Stage browser package under `dist/<stem>_web/`; requires a built WASM site host |

For a configured renderer use `MUI_DEV_BIN`; for a known Mocida workspace use
`MOCIDA_RS_DIR`. For a prepared web host, `MUI_WEB_DIR` points to the directory
containing `mui-dev.js` and `mui_dev.wasm`. If the runtime is unavailable, report
static/type/template verification only; emitted source or web files are not
evidence of rendering.

- For a `Stack`, `align` controls the cross axis and `justify` the main axis.
  Do not assume CSS property names and values transfer to MocidaUI. Use
  `TextArea` for multiline input.
- Keep signal-dependent UI dynamic; do not replace it with a literal just to
  make static codegen look right. A host-backed `App() { host: "…" }` may need
  its actual reducer and tick loop, not a generated static imitation.
- Verify relative assets under the app's root. `mocida://` logical paths
  require host registration; use real absolute asset paths when registering in
  a custom host. Apple system symbol icons need a real fallback on non-Apple
  renderers.
- Verify the affected view at the actual window size and trigger the changed
  interaction. For runtime-sensitive work, check both initial render and
  state updates; for web packages, verify files and then open a matching real
  host separately.
