---
name: mocidaui-programming
description: Author and verify MocidaUI .mui documents or .mika files with App()/view. Use for widgets, signals, assets, runtime previews and real host interactions. Not for plain Mikasa CLI work or generic web UI.
---

# Build a MocidaUI view

Start with the existing app host. A `.mui` file or recognized `App()`/`view` in `.mika` is a UI document, not an Astra native CLI program. `App()` selects the window and its `mainContent`. [preview.mui](examples/preview.mui) is a small standalone example.

| Task | Command and limit |
| --- | --- |
| Static syntax check | `mikasa check app.mui`; does not render |
| Preview formatting | `mikasa fmt app.mui --stdout`; does not save |
| Run with a compatible host | `mikasa run app.mui`; standalone development uses `mui-dev` (explicit `MUI_DEV_BIN`), host-backed apps may run their declared host |
| Prepare native UI | `mikasa build app.mui`; uses the declared host path if found, otherwise generates a project under `<output>/mui/` (normally `dist/mui/`), with a discoverable Mocida Rust workspace |
| Compile native UI | `mikasa build app.mui --release` requests compilation; needs the Rust toolchain and the target Mocida SDK/runtime |
| Stage for browser | `mikasa build app.mui --web`; uses an existing WASM site host, not proof of a working render |

Use `MOCIDA_RS_DIR` for the Mocida Rust workspace and `MUI_WEB_DIR` for a prepared web host containing `mui-dev.js` and `mui_dev.wasm`. Preserve signal-dependent UI and the real reducer/tick loop; static code generation is not a substitute for a missing host. Plain Mikasa function contracts are not annotations for a `view` or click handler.

For `Stack`, `align` is cross-axis and `justify` is main-axis. Use `TextArea` for multiline input. Verify relative assets from the app root, register `mocida://` logical assets with absolute paths in a custom host, and supply a fallback for Apple system symbols on non-Apple renderers.

For runtime behavior use the intended host at the affected size, trigger the changed interaction and check the resulting state. If only static checks, generation or packaging ran, report exactly that.
